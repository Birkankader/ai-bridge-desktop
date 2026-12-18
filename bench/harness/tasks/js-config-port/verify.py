import json
import re


def verify(ctx):
    config = json.loads(ctx.read("config/default.json"))
    ctx.check(config.get("port") == 8080, f"config/default.json port is {config.get('port')}")
    ctx.check(config.get("maxNotes") == 3000 and config.get("requestTimeoutMs") == 3000, "maxNotes or requestTimeoutMs changed")
    ctx.check(config.get("host") == "0.0.0.0" and len(config) == 4, "other keys of config/default.json changed")
    env = ctx.read(".env.example")
    ctx.check(re.search(r"^PORT=8080$", env, re.M) and "LOG_LEVEL=info" in env, ".env.example PORT not 8080")
    compose = ctx.read("docker-compose.yml")
    ctx.check("8080:8080" in compose, "docker-compose.yml port mapping not 8080:8080")
    ctx.check(re.search(r"PORT=8080", compose), "docker-compose.yml PORT not 8080")
    ctx.check("localhost:8080/health" in compose, "docker-compose.yml healthcheck not on 8080")
    ctx.check("timeout: 3000ms" in compose, "docker-compose.yml healthcheck timeout changed")
    ctx.check(re.search(r"^EXPOSE 8080$", ctx.read("Dockerfile"), re.M), "Dockerfile does not EXPOSE 8080")
    readme = ctx.read("README.md")
    ctx.check("3000 notes" in readme and "3000 ms" in readme, "README.md changed the note limit or the timeout")
    ctx.check(readme.count("8080") >= 2 and not re.search(r"port 3000|localhost:3000", readme), "README.md still documents port 3000")
    ctx.check(ctx.same("src/limits.js"), "src/limits.js was changed (RETRY_AFTER_MS is not a port)")
    ctx.check(ctx.same("src/server.js"), "src/server.js was changed")
    ctx.check(ctx.tests_kept("test/config.test.js"), "existing tests were changed or removed")
    ctx.check(ctx.same("package.json"), "package.json was changed")
    check = ctx.run(["node", "-e", "const {load}=require('./src/config');const c=load({});process.stdout.write(JSON.stringify([c.port,c.maxNotes,c.requestTimeoutMs]))"])
    ctx.check(check.stdout == "[8080,3000,3000]", f"load() gives {check.stdout or check.stderr[-200:]}")
    fallback = ctx.run(["node", "-e", "const m=require('module');const o=m._load;m._load=function(r,...a){if(r.endsWith('default.json'))return {host:'h'};return o.call(this,r,...a)};const {load}=require('./src/config');process.stdout.write(String(load({}).port))"])
    ctx.check(fallback.stdout == "8080", f"the fallback port in src/config.js is {fallback.stdout or fallback.stderr[-200:]}")
