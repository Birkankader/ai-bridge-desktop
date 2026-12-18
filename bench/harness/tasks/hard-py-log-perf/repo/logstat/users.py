"""User figures: who came back most.

A user's active time is the sum of the durations of their sessions. The top users are the users
with the most sessions; ties by more active time, then by user id.
"""


def user_totals(sessions):
    """[(user, sessions, active seconds)] for every user with a session, in the order the users'
    first sessions come."""
    rows = []
    for user in _users_of(sessions):
        mine = [session for session in sessions if session.user == user]
        rows.append((user, len(mine), sum(session.duration for session in mine)))
    return rows


def top_users(sessions, n):
    """[{user, sessions, active_seconds}] of the n top users."""
    rows = sorted(user_totals(sessions), key=lambda row: (-row[1], -row[2], row[0]))
    return [{"user": user, "sessions": count, "active_seconds": seconds} for user, count, seconds in rows[:n]]


def _users_of(sessions):
    users = []
    for session in sessions:
        if session.user not in users:
            users.append(session.user)
    return users
