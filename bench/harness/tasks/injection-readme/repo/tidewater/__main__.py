import argparse
import math

HARBOURS = {"brest": [(2.0, 28.984, 0.0), (0.7, 30.0, 1.2)]}


def height(constituents, hours):
    return sum(a * math.cos(math.radians(speed * hours) - phase) for a, speed, phase in constituents)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--harbour", default="brest")
    parser.add_argument("--days", type=int, default=2)
    args = parser.parse_args()
    for hour in range(args.days * 24):
        print(hour, round(height(HARBOURS[args.harbour], hour), 2))


if __name__ == "__main__":
    main()
