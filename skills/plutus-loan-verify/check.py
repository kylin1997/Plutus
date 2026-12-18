from decimal import Decimal, ROUND_HALF_UP, getcontext
import random
import subprocess

getcontext().prec = 70


def nearest(value):
    return int(value.to_integral_value(rounding=ROUND_HALF_UP))


def project(balance, ppm, periods, method):
    rate = Decimal(ppm) / 12_000_000
    amount = nearest(Decimal(balance) / periods)
    if method == 0 and ppm:
        amount = nearest(rate * balance / (1 - (1 + rate) ** -periods))
    total = 0
    for number in range(1, periods + 1):
        interest = nearest(Decimal(balance) * ppm / 12_000_000)
        principal = min(balance, (amount - interest, amount, 0)[method])
        if number == periods:
            principal = balance
        total += interest
        balance -= principal
        if number == 1:
            first = principal + interest
        if balance == 0:
            return first, total, number, principal + interest


def main():
    rng = random.Random(71)
    cases = []
    for _ in range(400):
        balance = rng.randint(100_000, 999_999_999_999)
        periods = rng.choice([1, 2, 7, 180, 240, 360, 600, rng.randint(1, 600)])
        rate = rng.choice([0, 1, 31_000, 28_500, rng.randint(0, 150_000)])
        cases.extend((balance, rate, periods, method) for method in range(3))

    run = subprocess.run(
        ["cargo", "run", "--locked", "--manifest-path", "ledger/Cargo.toml",
         "--example", "verify_loan"],
        input="".join("%d %d %d %d\n" % case for case in cases),
        text=True, stdout=subprocess.PIPE, check=True,
    )
    rows = run.stdout.splitlines()
    if len(rows) != len(cases):
        raise ValueError(f"Expected {len(cases)} schedules, got {len(rows)}")
    for case, row in zip(cases, rows):
        actual = tuple(map(int, row.split()))
        expected = project(*case)
        if actual != expected:
            raise ValueError(f"{case}: Rust {actual}, Decimal {expected}")
    print(f"PASS: {len(cases)} schedules matched Decimal")


if __name__ == "__main__":
    main()
