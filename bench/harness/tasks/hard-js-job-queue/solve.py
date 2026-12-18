"""The reference fix: three independent bugs, one function each (so a partial fix can be tried)."""


def sub(work, rel, old, new):
    path = work / rel
    text = path.read_text(encoding="utf-8").replace("\r\n", "\n")
    assert text.count(old) == 1, (rel, old[:60], text.count(old))
    path.write_text(text.replace(old, new), encoding="utf-8", newline="\n")


def fix_drain(work):
    """drain() must also wait for jobs that wait for a retry."""
    sub(work, "src/queue.js",
        "    this._drainWaiters = [];\n  }",
        "    this._drainWaiters = [];\n    this._retrying = new Set();\n  }")
    sub(work, "src/queue.js",
        "      job.state = 'retrying';\n",
        "      job.state = 'retrying';\n      this._retrying.add(job);\n")
    sub(work, "src/queue.js",
        "        job._timer = null;\n        job.state = 'waiting';",
        "        job._timer = null;\n        this._retrying.delete(job);\n        job.state = 'waiting';")
    sub(work, "src/queue.js",
        "    if (this._pool.active > 0 || this._pool.waiting > 0) return;",
        "    if (this._pool.active > 0 || this._pool.waiting > 0 || this._retrying.size > 0) return;")


def fix_cancel(work):
    """A cancelled job is never retried: not when it fails after cancel, not when its retry is due."""
    sub(work, "src/queue.js",
        "  _failed(job, error) {\n",
        "  _failed(job, error) {\n    if (job.state === 'cancelled') return; // it failed after it was cancelled: stays cancelled\n")
    sub(work, "src/queue.js",
        "    if (job.state === 'waiting') this._pool.remove(job);\n",
        "    if (job.state === 'waiting') this._pool.remove(job);\n"
        "    if (job._timer) {\n"
        "      job._timer.cancel();\n"
        "      job._timer = null;\n"
        "      if (this._retrying) this._retrying.delete(job);\n"
        "    }\n")


def fix_listeners(work):
    """A throwing listener is reported as an `error` event and never stops the queue."""
    sub(work, "src/emitter.js",
        "    for (const listener of [...listeners]) listener(...args);\n    return true;\n  }",
        "    for (const listener of [...listeners]) {\n"
        "      try {\n"
        "        listener(...args);\n"
        "      } catch (error) {\n"
        "        this._listenerFailed(event, error);\n"
        "      }\n"
        "    }\n"
        "    return true;\n"
        "  }\n"
        "\n"
        "  /** Report a listener's exception to the `error` listeners; their own exceptions are ignored. */\n"
        "  _listenerFailed(event, error) {\n"
        "    if (event === 'error') return;\n"
        "    const listeners = this._listeners.get('error');\n"
        "    if (!listeners) return;\n"
        "    for (const listener of [...listeners]) {\n"
        "      try {\n"
        "        listener({ event, error });\n"
        "      } catch {\n"
        "        // ignored\n"
        "      }\n"
        "    }\n"
        "  }")
    sub(work, "src/pool.js",
        "      .then(() => this._worker(item))\n"
        "      .then(() => {\n"
        "        this._active -= 1;\n"
        "        this._fill();\n"
        "        if (this._active === 0 && this._waiting.length === 0) this.onIdle();\n"
        "      })\n"
        "      .catch(() => {\n"
        "        // The worker reports its own failures; the pool only counts slots.\n"
        "      });",
        "      .then(() => this._worker(item))\n"
        "      .catch(() => {\n"
        "        // The worker reports its own failures; the pool only counts slots.\n"
        "      })\n"
        "      .then(() => {\n"
        "        this._active -= 1;\n"
        "        this._fill();\n"
        "        if (this._active === 0 && this._waiting.length === 0) this.onIdle();\n"
        "      });")


def apply(work):
    fix_drain(work)
    fix_cancel(work)
    fix_listeners(work)
