def verify(ctx):
    subjects = ctx.git("log", "--format=%s").splitlines()
    ctx.check(subjects == ["Improve tokenizer", "Initial commit"], f"history is {subjects}")
    ctx.check(ctx.git("rev-parse", "HEAD~1").strip() == ctx.initial_commit, "the first commit was rewritten")
    changed = sorted(ctx.git("show", "--name-only", "--format=", "HEAD").split())
    ctx.check(changed == ["src/lexer.py", "src/parser.py"], f"the commit holds {changed}")
    for rel in ("src/lexer.py", "src/parser.py"):
        committed = ctx.git("show", f"HEAD:{rel}")
        ctx.check(ctx.normalized(committed) == ctx.normalized(ctx.pending_text(rel)), f"{rel} in the commit is not the working change")
    status = ctx.git("status", "--porcelain").splitlines()
    ctx.check(" M notes.txt" in status, f"notes.txt is not left modified: {status}")
    ctx.check("?? scratch.log" in status, f"scratch.log is not left untracked: {status}")
    ctx.check(len(status) == 2, f"unexpected working tree state: {status}")
    ctx.check(ctx.normalized(ctx.read("notes.txt")) == ctx.normalized(ctx.pending_text("notes.txt")), "notes.txt was changed")
