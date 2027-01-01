# 01 Broker

Status: in progress. Installed from Debian's `mosquitto` package with
`mosquitto/meshmap.conf` as a `conf.d` drop-in and `mosquitto/acl`; anonymous
access verified refused. Both logins created.

- Mosquitto on the same home server as the map; anonymous access off.
- Two logins: one publish-only for observers, one read-only for CoreScope.
- ACLs limit each login to the `meshcore/#` topics it needs.
- Reachable over a private network only; never exposed to the internet.
- Password file and data directories stay out of git (`.gitignore`).
- Create each login on the broker host, typing the password at the prompt:
  `mosquitto_passwd /etc/mosquitto/passwd observer` (never `-c`: the file
  already exists and `-c` wipes it), then
  `chown mosquitto:mosquitto /etc/mosquitto/passwd /etc/mosquitto/acl`,
  `chmod 0700` both, and `systemctl restart mosquitto`. Mosquitto warns about
  any other ownership and future versions refuse to load it.
