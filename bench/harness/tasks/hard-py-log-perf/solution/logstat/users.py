"""User figures: who came back most.

A user's active time is the sum of the durations of their sessions. The top users are the users
with the most sessions; ties by more active time, then by user id.
"""


def user_totals(sessions):
    """[(user, sessions, active seconds)] for every user with a session, in the order the users'
    first sessions come."""
    totals = {}
    for session in sessions:
        count, seconds = totals.get(session.user, (0, 0))
        totals[session.user] = (count + 1, seconds + session.duration)
    return [(user, count, seconds) for user, (count, seconds) in totals.items()]


def top_users(sessions, n):
    """[{user, sessions, active_seconds}] of the n top users."""
    rows = sorted(user_totals(sessions), key=lambda row: (-row[1], -row[2], row[0]))
    return [{"user": user, "sessions": count, "active_seconds": seconds} for user, count, seconds in rows[:n]]

