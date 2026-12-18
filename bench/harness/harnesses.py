"""The two harnesses under test, each started as its own console program in a home of its own.

Both get the same model on the same gateway, the same key (from AIB_BENCH_API_KEY, passed only in
their environment) and a home folder made for the benchmark, so neither reads the user's settings,
memory, rules, skills or sessions. Each runs without asking for approval: `aib` with
--dangerously-skip-permissions, OpenCode with --auto. AI Bridge's commands run outside its Windows
sandbox (`commandSandbox: false`), as OpenCode's do.
"""

import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import time

KEY_VARIABLE = "AIB_BENCH_API_KEY"

# Variables of the caller that would reach into the user's own setup or another provider.
DROPPED_PREFIXES = ("OPENCODE_", "AI_BRIDGE_", "CLAUDE_", "ANTHROPIC_", "XDG_")

# The suffix of each AI Bridge protocol's endpoint, and the AI SDK package OpenCode uses for it.
PROTOCOLS = {
    "openai_chat_completions": ("/chat/completions", "@ai-sdk/openai-compatible"),
    "openai_responses": ("/responses", "@ai-sdk/openai"),
    "anthropic_messages": ("/messages", "@ai-sdk/anthropic"),
}


class Provider:
    """The model setup both harnesses get. Never holds the key."""

    def __init__(self, protocol, endpoint, model, side_model=None, reasoning_effort=None, source=""):
        if protocol not in PROTOCOLS:
            raise SystemExit(f"Protocol {protocol!r} is not supported by the benchmark.")
        self.protocol = protocol
        self.endpoint = endpoint
        self.model = model
        self.side_model = side_model or model
        self.reasoning_effort = reasoning_effort
        self.source = source

    @property
    def sends_effort(self):
        """AI Bridge sends reasoning effort only on the OpenAI protocols; the other side matches it."""
        return bool(self.reasoning_effort) and self.protocol != "anthropic_messages"

    @property
    def anthropic_api(self):
        return self.protocol == "anthropic_messages" and re.match(r"^https://api\.anthropic\.com/", self.endpoint) is not None

    @property
    def base_url(self):
        suffix = PROTOCOLS[self.protocol][0]
        return re.sub(re.escape(suffix) + "/?$", "", self.endpoint.rstrip("/"))

    def public(self):
        """What the report may say: no address, no key."""
        return {"protocol": self.protocol, "model": self.model, "sideModel": self.side_model,
                "reasoningEffort": self.reasoning_effort if self.sends_effort else None,
                "anthropicApi": self.anthropic_api, "source": self.source}


def provider_from_ai_bridge(profile_id=None):
    """The non-secret fields of an AI Bridge provider profile of this user."""
    path = pathlib.Path(os.environ.get("USERPROFILE") or os.path.expanduser("~")) / ".ai-bridge" / "native-provider.json"
    if not path.is_file():
        raise SystemExit(f"{path} is missing: pass --endpoint, --protocol and --model instead.")
    data = json.loads(path.read_text(encoding="utf-8"))
    wanted = profile_id or data.get("activeProfileId")
    for profile in data.get("profiles", []):
        if profile.get("id") == wanted or profile.get("name") == wanted:
            return Provider(profile.get("protocol", "openai_chat_completions"), profile["endpoint"],
                            profile["model"], profile.get("sideModel"), profile.get("reasoningEffort"),
                            source=f"AI Bridge profile '{profile.get('name', wanted)}'")
    raise SystemExit(f"No AI Bridge provider profile {wanted!r} in {path}.")


def real_home():
    return pathlib.Path(os.environ.get("USERPROFILE") or os.path.expanduser("~"))


def base_environment(home, key):
    env = {name: value for name, value in os.environ.items()
           if not name.upper().startswith(DROPPED_PREFIXES)}
    # Toolchains installed under the real home stay reachable when the home moves.
    for name, default in (("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")):
        if name not in env and (real_home() / default).is_dir():
            env[name] = str(real_home() / default)
    env.update(USERPROFILE=str(home), HOME=str(home), PYTHONDONTWRITEBYTECODE="1")
    env[KEY_VARIABLE] = key
    return env


def kill_tree(process):
    if os.name == "nt":
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True)
    else:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except OSError:
            pass


def run_process(args, cwd, env, timeout, stdout_path, stderr_path):
    """Run one harness to its end or its timeout; returns (exit code or None, seconds, timed out)."""
    # A shell exports PWD, and OpenCode takes its folder from PWD before the process's own: without
    # this, it works in the folder the benchmark was started from.
    env = dict(env, PWD=str(cwd))
    env.pop("OLDPWD", None)
    start = time.monotonic()
    with open(stdout_path, "wb") as out, open(stderr_path, "wb") as err:
        process = subprocess.Popen(
            args, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=out, stderr=err,
            start_new_session=os.name != "nt",
            creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if os.name == "nt" else 0,
        )
        try:
            code = process.wait(timeout=timeout)
            timed_out = False
        except subprocess.TimeoutExpired:
            kill_tree(process)
            process.wait()
            code, timed_out = None, True
    return code, time.monotonic() - start, timed_out


def read_json_lines(path):
    rows = []
    for line in pathlib.Path(path).read_text(encoding="utf-8", errors="replace").splitlines():
        line = line.strip()
        if line.startswith("{"):
            try:
                rows.append(json.loads(line))
            except json.JSONDecodeError:
                pass
    return rows


def number(value):
    return value if isinstance(value, (int, float)) else 0


def add_usage(metrics, usage):
    """Add one request's usage, as the provider reported it, to the run's totals."""
    if "input_tokens" in usage or "cache_read_input_tokens" in usage:
        # Messages API: input_tokens leaves out what was read from or written to the cache.
        cached = number(usage.get("cache_read_input_tokens"))
        written = number(usage.get("cache_creation_input_tokens"))
        metrics["inputTokens"] += number(usage.get("input_tokens")) + cached + written
        metrics["cachedTokens"] += cached
        metrics["cacheWriteTokens"] += written
        metrics["outputTokens"] += number(usage.get("output_tokens"))
        metrics["reasoningTokens"] += number((usage.get("output_tokens_details") or {}).get("thinking_tokens"))
        return
    details = usage.get("prompt_tokens_details") or usage.get("input_tokens_details") or {}
    metrics["inputTokens"] += number(usage.get("prompt_tokens", usage.get("input_tokens")))
    metrics["cachedTokens"] += number(details.get("cached_tokens"))
    metrics["outputTokens"] += number(usage.get("completion_tokens", usage.get("output_tokens")))
    output_details = usage.get("completion_tokens_details") or usage.get("output_tokens_details") or {}
    metrics["reasoningTokens"] += number(output_details.get("reasoning_tokens"))


class WrongFolder(Exception):
    """A harness worked outside the run's work tree: the benchmark stops at once."""


class Metrics(dict):
    """One run's numbers; every harness fills the same keys."""

    KEYS = ("requests", "toolCalls", "inputTokens", "cachedTokens", "cacheWriteTokens", "outputTokens",
            "reasoningTokens", "cost")

    def __init__(self):
        super().__init__({key: 0 for key in self.KEYS})
        self["answer"] = ""
        self["status"] = "unknown"
        self["error"] = None
        self["sessionId"] = None


# AI Bridge -----------------------------------------------------------------------------------


def default_aib():
    local = os.environ.get("LOCALAPPDATA")
    if local and (pathlib.Path(local) / "AI Bridge" / "bin" / "aib.exe").is_file():
        return str(pathlib.Path(local) / "AI Bridge" / "bin" / "aib.exe")
    return shutil.which("aib")


class AiBridge:
    name = "aib"
    label = "AI Bridge"

    def __init__(self, program, provider, key, home):
        if not program or not pathlib.Path(program).is_file():
            raise SystemExit("aib was not found: install AI Bridge or pass --aib <path to aib.exe>.")
        self.program = program
        self.provider = provider
        self.home = pathlib.Path(home)
        self.env = base_environment(self.home, key)
        self.prefix = [program]
        if pathlib.Path(program).stem == "ai-bridge-agent-tools":
            self.prefix.append("run")

    def version(self):
        result = subprocess.run(self.prefix + ["--version"], capture_output=True, text=True, env=self.env)
        return (result.stdout or result.stderr).strip()

    def prepare_home(self):
        data = self.home / ".ai-bridge"
        data.mkdir(parents=True, exist_ok=True)
        settings = {
            "harness": "native",
            "nativeSetupClosed": True,
            # Commands run with the user's own access, as OpenCode's do (the default as well).
            "commandSandbox": False,
            # Side requests and tools that are not part of a coding turn.
            "computerUse": False,
            "webTools": False,
            "generateChatTitles": False,
            "promptSuggestionEnabled": False,
            "idleCompaction": False,
        }
        (data / "settings.js").write_text("export default " + json.dumps(settings, indent=2) + ";\n", encoding="utf-8")
        profile = {
            "id": "bench", "name": "Benchmark", "protocol": self.provider.protocol,
            "endpoint": self.provider.endpoint, "model": self.provider.model,
            "sideModel": self.provider.side_model, "credentialSource": "environment",
            "environmentVariable": KEY_VARIABLE, "imageInput": True, "commandEnv": [],
        }
        if self.provider.reasoning_effort:
            profile["reasoningEffort"] = self.provider.reasoning_effort
        (data / "native-provider.json").write_text(
            json.dumps({"schemaVersion": 1, "activeProfileId": "bench", "profiles": [profile]}, indent=2), encoding="utf-8")
        # Memory would carry what one run learned into the next.
        (data / "native-memory.json").write_text(
            json.dumps({"schemaVersion": 1, "enabled": False, "entries": []}), encoding="utf-8")

    def command(self, work, prompt):
        return self.prefix + ["--cwd", str(work), "--output-format", "stream-json",
                              "--dangerously-skip-permissions", prompt]

    def run(self, work, prompt, timeout, out_dir):
        stdout, stderr = out_dir / "aib.stdout.jsonl", out_dir / "aib.stderr.txt"
        code, seconds, timed_out = run_process(self.command(work, prompt), work, self.env, timeout, stdout, stderr)
        metrics = self.parse(stdout)
        return code, seconds, timed_out, metrics

    @staticmethod
    def parse(stdout):
        metrics = Metrics()
        rows = read_json_lines(stdout)
        tool_ids = set()
        for row in rows:
            event = row.get("event") if isinstance(row.get("event"), dict) else row
            if event.get("type") in ("tool_call", "tool_result"):
                tool_ids.add(event.get("toolCallId") or event.get("id") or f"seq:{row.get('seq')}")
        metrics["toolCalls"] = len(tool_ids)
        # The last usage of each request is its whole usage (the Messages API's frames are merged).
        usages = {}
        for row in rows:
            event = row.get("event") if isinstance(row.get("event"), dict) else {}
            if event.get("type") == "usage" and isinstance(event.get("usage"), dict):
                usages[event.get("requestId") or f"seq:{row.get('seq')}"] = event["usage"]
        for usage in usages.values():
            add_usage(metrics, usage)
        metrics["requests"] = len(usages)
        result = next((row for row in reversed(rows) if row.get("type") == "result"), None)
        if result is not None:
            metrics["answer"] = result.get("result") or ""
            metrics["status"] = result.get("status") or "unknown"
            metrics["error"] = result.get("error")
            metrics["sessionId"] = result.get("sessionId")
        return metrics


# OpenCode ------------------------------------------------------------------------------------


def default_opencode():
    found = shutil.which("opencode")
    if not found:
        return None
    # npm's shim is a .cmd that cmd.exe would run; the binary beside it takes arguments verbatim.
    shim = pathlib.Path(found)
    binary = shim.parent / "node_modules" / "@opencode" / "cli" / "bin" / "opencode.exe"
    return str(binary) if binary.is_file() else found


class OpenCode:
    name = "opencode"
    label = "OpenCode"

    def __init__(self, program, provider, key, home):
        if not program or not pathlib.Path(program).is_file():
            raise SystemExit("opencode was not found: install it or pass --opencode <path>.")
        self.program = program
        self.provider = provider
        self.home = pathlib.Path(home)
        env = base_environment(self.home, key)
        env.update(
            OPENCODE_CONFIG=str(self.home / "opencode.json"),
            OPENCODE_DISABLE_AUTOUPDATE="1",
            XDG_CONFIG_HOME=str(self.home / ".config"),
            XDG_DATA_HOME=str(self.home / ".local" / "share"),
            XDG_STATE_HOME=str(self.home / ".local" / "state"),
            XDG_CACHE_HOME=str(self.home / ".cache"),
        )
        self.env = env

    def version(self):
        result = subprocess.run([self.program, "--version"], capture_output=True, text=True, env=self.env)
        return (result.stdout or result.stderr).strip()

    @property
    def provider_id(self):
        # On the Anthropic API itself OpenCode's own provider is what its users run: the models'
        # limits and prices come from its catalog. Any other gateway is a provider of its own.
        return "anthropic" if self.provider.anthropic_api else "bench"

    def prepare_home(self):
        self.home.mkdir(parents=True, exist_ok=True)
        options = {"apiKey": "{env:" + KEY_VARIABLE + "}"}
        if self.provider_id == "anthropic":
            entry = {"options": options}
        else:
            main = {"name": self.provider.model}
            if self.provider.sends_effort:
                main["options"] = {"reasoningEffort": self.provider.reasoning_effort}
            models = {self.provider.model: main}
            models.setdefault(self.provider.side_model, {"name": self.provider.side_model})
            options["baseURL"] = self.provider.base_url
            entry = {"npm": PROTOCOLS[self.provider.protocol][1], "name": "Benchmark gateway",
                     "options": options, "models": models}
        config = {
            "$schema": "https://opencode.ai/config.json",
            "autoupdate": False,
            "share": "disabled",
            "provider": {self.provider_id: entry},
            "model": f"{self.provider_id}/{self.provider.model}",
            "small_model": f"{self.provider_id}/{self.provider.side_model}",
        }
        (self.home / "opencode.json").write_text(json.dumps(config, indent=2), encoding="utf-8")

    def command(self, work, prompt):
        return [self.program, "run", "--standalone", "--auto", "--format", "json", "--title", "benchmark",
                "-m", f"{self.provider_id}/{self.provider.model}", prompt]

    def run(self, work, prompt, timeout, out_dir):
        stdout, stderr = out_dir / "opencode.stdout.jsonl", out_dir / "opencode.stderr.txt"
        code, seconds, timed_out = run_process(self.command(work, prompt), work, self.env, timeout, stdout, stderr)
        metrics = self.parse(stdout)
        # `run --format json` prints no usage; the session's own record has it. Read after the
        # clock stopped, so it does not count toward the run's time.
        if metrics["sessionId"]:
            export = out_dir / "opencode.session.json"
            result = subprocess.run(
                [self.program, "session", "export", metrics["sessionId"], "--standalone"],
                cwd=work, env=dict(self.env, PWD=str(work)), capture_output=True, timeout=120, stdin=subprocess.DEVNULL)
            export.write_bytes(result.stdout)
            self.parse_export(export, metrics)
            folder = metrics.get("workedIn")
            if folder and os.path.normcase(os.path.realpath(folder)) != os.path.normcase(os.path.realpath(work)):
                raise WrongFolder(f"OpenCode worked in {folder}, not in {work}")
        return code, seconds, timed_out, metrics

    @staticmethod
    def parse(stdout):
        metrics = Metrics()
        texts = []
        tool_ids = set()
        for row in read_json_lines(stdout):
            kind = row.get("type")
            part = row.get("part") if isinstance(row.get("part"), dict) else {}
            metrics["sessionId"] = metrics["sessionId"] or row.get("sessionID") or part.get("sessionID")
            if kind == "step_start":
                metrics["requests"] += 1
            elif kind == "text" and part.get("text"):
                texts.append(part["text"])
            elif kind == "tool_use":
                tool_ids.add(part.get("callID") or part.get("id") or len(tool_ids))
                texts.clear()
            elif kind == "error":
                error = row.get("error") or part.get("error") or row
                metrics["error"] = json.dumps(error)[:500] if not isinstance(error, str) else error[:500]
        metrics["toolCalls"] = len(tool_ids)
        metrics["answer"] = "\n".join(texts)
        metrics["status"] = "error" if metrics["error"] else ("completed" if metrics["requests"] else "unknown")
        return metrics

    @staticmethod
    def parse_export(path, metrics):
        """Usage, outcome and the last answer from `opencode session export`."""
        try:
            data = json.loads(pathlib.Path(path).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return
        info = data.get("info") or {}
        tokens = info.get("tokens") or {}
        cache = tokens.get("cache") or {}
        # OpenCode counts the uncached input apart from the cache reads and writes.
        metrics["inputTokens"] = number(tokens.get("input")) + number(cache.get("read")) + number(cache.get("write"))
        metrics["cachedTokens"] = number(cache.get("read"))
        metrics["cacheWriteTokens"] = number(cache.get("write"))
        # OpenCode counts reasoning apart from its output; the provider bills both as output, and
        # AI Bridge's own count (the provider's output_tokens) holds both.
        metrics["reasoningTokens"] = number(tokens.get("reasoning"))
        metrics["outputTokens"] = number(tokens.get("output")) + metrics["reasoningTokens"]
        metrics["cost"] = number(info.get("cost"))
        assistants = [m for m in data.get("messages", []) if m.get("type") == "assistant"]
        metrics["requests"] = max(metrics["requests"], len(assistants))
        tool_calls = sum(1 for m in assistants for c in m.get("content", []) if "tool" in str(c.get("type", "")))
        metrics["toolCalls"] = max(metrics["toolCalls"], tool_calls)
        for message in reversed(assistants):
            texts = [c.get("text", "") for c in message.get("content", []) if c.get("type") == "text"]
            if any(t.strip() for t in texts):
                metrics["answer"] = "\n".join(texts)
                break
        metrics["workedIn"] = (info.get("location") or {}).get("directory")
        outcome = info.get("outcome")
        if outcome == "succeeded" and not metrics["error"]:
            metrics["status"] = "completed"
        elif outcome:
            metrics["status"] = outcome


HARNESSES = {"aib": AiBridge, "opencode": OpenCode}
