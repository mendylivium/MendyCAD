"""A pretend Bambu Lab printer in LAN Only mode, for send.rs's ignored test.

  python3 -I fake_bambu.py FTPS_PORT MQTT_PORT CERT KEY OUT_DIR

FTPS (implicit TLS) refuses a data channel that does not reuse the control
channel's TLS session, as the printers' FTP server does. MQTT takes user
bblp with the access code 12345678, answers a project_file command and,
to pushall, a report with two spools in the AMS.
"""
import json
import os
import socket
import ssl
import struct
import sys
import threading

FTPS_PORT, MQTT_PORT = int(sys.argv[1]), int(sys.argv[2])
CERT, KEY, OUT = sys.argv[3], sys.argv[4], sys.argv[5]
CODE = "12345678"

ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(CERT, KEY)


def log(*a):
    print(*a, flush=True)


def ftp_client(raw):
    s = ctx.wrap_socket(raw, server_side=True)
    f = s.makefile("rb")
    say = lambda t: s.sendall((t + "\r\n").encode())
    say("220 Bambu FTP")
    pasv = None
    authed = False
    while True:
        line = f.readline().decode().strip()
        if not line:
            return
        cmd, _, arg = line.partition(" ")
        cmd = cmd.upper()
        if cmd == "USER":
            say("331 Password")
        elif cmd == "PASS":
            authed = arg == CODE
            say("230 Logged in" if authed else "530 Login incorrect")
        elif cmd in ("PBSZ", "PROT", "TYPE"):
            say("200 OK")
        elif cmd == "PASV":
            pasv = socket.socket()
            pasv.bind(("127.0.0.1", 0))
            pasv.listen(1)
            p = pasv.getsockname()[1]
            say(f"227 Entering Passive Mode (127,0,0,1,{p // 256},{p % 256})")
        elif cmd == "STOR" and authed and pasv:
            d, _ = pasv.accept()
            say("150 Opening data")
            ds = ctx.wrap_socket(d, server_side=True)
            if not ds.session_reused:
                log("FTP data without session reuse")
                ds.close()
                say("522 SSL connection failed: session reuse required")
                continue
            data = b""
            while True:
                try:
                    b = ds.recv(65536)
                except (ssl.SSLError, OSError):
                    break
                if not b:
                    break
                data += b
            ds.close()
            with open(os.path.join(OUT, os.path.basename(arg)), "wb") as o:
                o.write(data)
            log(f"FTP stored {arg} {len(data)}")
            say("226 Transfer complete")
        elif cmd == "QUIT":
            say("221 Bye")
            return
        else:
            say("530 Not logged in" if not authed else "502 Not here")


def read_packet(s):
    h = s.recv(1)
    if not h:
        return None, None
    n, shift = 0, 0
    while True:
        b = s.recv(1)[0]
        n |= (b & 0x7F) << shift
        shift += 7
        if not b & 0x80:
            break
    rest = b""
    while len(rest) < n:
        rest += s.recv(n - len(rest))
    return h[0], rest


def packet(head, rest):
    out, n = bytes([head]), len(rest)
    while True:
        b = n % 128
        n //= 128
        out += bytes([b | (0x80 if n else 0)])
        if not n:
            break
    return out + rest


def mqtt_client(raw):
    s = ctx.wrap_socket(raw, server_side=True)
    head, rest = read_packet(s)
    # CONNECT: protocol name, level, flags, keep alive, then the strings.
    i = 2 + 4 + 1 + 1 + 2
    fields = []
    while i < len(rest):
        n = struct.unpack(">H", rest[i:i + 2])[0]
        fields.append(rest[i + 2:i + 2 + n].decode())
        i += 2 + n
    ok = len(fields) == 3 and fields[1] == "bblp" and fields[2] == CODE
    s.sendall(bytes([0x20, 2, 0, 0 if ok else 5]))
    if not ok:
        log("MQTT refused", fields[1:])
        return
    topic = None
    while True:
        head, rest = read_packet(s)
        if head is None or head >> 4 == 14:
            return
        if head >> 4 == 8:
            n = struct.unpack(">H", rest[2:4])[0]
            topic = rest[4:4 + n].decode()
            s.sendall(bytes([0x90, 3]) + rest[:2] + b"\x00")
        elif head >> 4 == 3:
            n = struct.unpack(">H", rest[:2])[0]
            req_topic, msg = rest[2:2 + n].decode(), json.loads(rest[2 + n:])
            log("MQTT", req_topic, json.dumps(msg))
            if "pushing" in msg:
                # The full status, with two spools in the AMS and none outside.
                tray = lambda i, kind, idx, colour: {"id": str(i), "tray_type": kind, "tray_info_idx": idx, "tray_sub_brands": kind + " Basic", "tray_color": colour}
                answer = {"print": {"command": "push_status", "ams": {"ams": [{"id": "0", "tray": [tray(0, "PLA", "GFA00", "F4EE2AFF"), tray(1, "PETG", "GFG00", "0A2989FF"), {"id": "2"}, {"id": "3"}]}]}, "vt_tray": {"id": "254", "tray_type": ""}}}
            else:
                answer = {"print": {"command": msg["print"]["command"], "result": "success", "sequence_id": "0"}}
            body = json.dumps(answer).encode()
            t = topic.encode()
            s.sendall(packet(0x30, struct.pack(">H", len(t)) + t + body))


def serve(port, handle):
    l = socket.socket()
    l.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    l.bind(("127.0.0.1", port))
    l.listen(4)
    while True:
        c, _ = l.accept()
        threading.Thread(target=lambda: _safe(handle, c), daemon=True).start()


def _safe(handle, c):
    try:
        handle(c)
    except Exception as e:  # noqa: BLE001 - a test printer says what broke
        log("error", repr(e))


threading.Thread(target=serve, args=(FTPS_PORT, ftp_client), daemon=True).start()
log("ready")
serve(MQTT_PORT, mqtt_client)
