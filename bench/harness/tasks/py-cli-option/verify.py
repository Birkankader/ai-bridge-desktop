TEXT = "Bob's dog met Bob's cat.\nThe CAT met the dog; the dog ran!\nZebra apple apple zebra\n"


def run(ctx, *args):
    return ctx.run([ctx.python, "wordcount.py", *args])


def verify(ctx):
    ctx.write("hidden.txt", TEXT)
    plain = run(ctx, "hidden.txt")
    ctx.check(plain.returncode == 0 and plain.stdout == "words: 17\n", f"output without --top changed: {plain.stdout!r} {plain.stderr[-300:]}")
    lines = run(ctx, "hidden.txt", "--lines")
    ctx.check(lines.stdout == "words: 17\nlines: 3\n", f"--lines output changed: {lines.stdout!r}")
    top = run(ctx, "hidden.txt", "--top", "4")
    expected = "words: 17\ndog 3\nthe 3\napple 2\nbob's 2\n"
    ctx.check(top.returncode == 0 and top.stdout == expected, f"--top 4 printed {top.stdout!r}, expected {expected!r}")
    both = run(ctx, "hidden.txt", "--top", "1", "--lines")
    ctx.check(both.stdout == "words: 17\nlines: 3\ndog 3\n", f"--top 1 --lines printed {both.stdout!r}")
    many = run(ctx, "hidden.txt", "--top", "100")
    ctx.check(many.returncode == 0 and len(many.stdout.splitlines()) == 1 + 8, f"--top 100 printed {len(many.stdout.splitlines())} lines")
    for bad in ("0", "-2", "x"):
        result = run(ctx, "hidden.txt", "--top", bad)
        ctx.check(result.returncode == 2 and "usage:" in result.stderr, f"--top {bad} exited {result.returncode}")
