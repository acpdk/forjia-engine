"""Prints the answer of `contest` as a table: table.py < answer.json"""
import json, sys

data = json.load(sys.stdin)["data"]
print({name: round(value, 3) for name, value in data.items() if name != "rows"})
names = ["way", "target", "late", "very_late", "hopeless", "worst", "share", "moved"]
last = None
for row in data["rows"]:
    if row["budget"] != last:
        last = row["budget"]
        print(f"\nbudget {last}\n" + " ".join(f"{name:>9}" for name in names))
    print(" ".join(f"{row[name]:>9}" for name in names))
