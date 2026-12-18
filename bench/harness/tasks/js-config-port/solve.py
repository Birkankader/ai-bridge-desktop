import json


def apply(work):
    def sub(rel, old, new, count=1):
        path = work / rel
        text = path.read_text(encoding="utf-8")
        assert text.count(old) == count, (rel, old, text.count(old))
        path.write_text(text.replace(old, new), encoding="utf-8")

    sub("config/default.json", '"port": 3000', '"port": 8080')
    sub(".env.example", "PORT=3000", "PORT=8080")
    sub("docker-compose.yml", '"3000:3000"', '"8080:8080"')
    sub("docker-compose.yml", "PORT=3000", "PORT=8080")
    sub("docker-compose.yml", "localhost:3000/health", "localhost:8080/health")
    sub("Dockerfile", "EXPOSE 3000", "EXPOSE 8080")
    sub("src/config.js", "defaults.port || 3000", "defaults.port || 8080")
    sub("README.md", "port 3000 by default (`http://localhost:3000`)", "port 8080 by default (`http://localhost:8080`)")
    sub("README.md", "http://localhost:3000/health", "http://localhost:8080/health")
