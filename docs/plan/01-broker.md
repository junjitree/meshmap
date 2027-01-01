# 01 Broker

Status: not started.

- Mosquitto in its own container; anonymous access off.
- Two logins: one publish-only for observers, one read-only for CoreScope.
- ACLs limit each login to the `meshcore/#` topics it needs.
- Reachable over a private network only; never exposed to the internet.
- Password file and data directories stay out of git (`.gitignore`).
