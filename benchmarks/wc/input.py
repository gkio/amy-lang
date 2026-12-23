"""Prints 100 MB of random words, the same ones every time."""
import random
import sys

random.seed(7)
letters = "abcdefghijklmnopqrstuvwxyz"
words = ["".join(random.choices(letters, k=random.randint(1, 11))) for _ in range(5000)]
part = "".join(random.choice(words) + random.choice("          \n") for _ in range(200_000))
sys.stdout.write((part * (100_000_000 // len(part) + 1))[:100_000_000])
