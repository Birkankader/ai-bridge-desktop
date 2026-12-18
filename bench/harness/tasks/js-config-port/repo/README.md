# notes-api

A small notes service.

## Running

    npm start

The server listens on port 3000 by default (`http://localhost:3000`); set `PORT` to change it.
It keeps at most 3000 notes and gives up on a request after 3000 ms.

With Docker: `docker compose up`, then open http://localhost:3000/health.
