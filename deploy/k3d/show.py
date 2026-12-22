"""Skriv svaret fra /predict (på stdin) som en tabel. Kun standardbiblioteket."""

import json
import sys

answer = json.load(sys.stdin)
print(f"\nForudsigelse for {answer['date']} ({answer['area']}), EUR/MWh")
print(f"Model {answer['model_version']}\n")
print("time  forudsagt   i går")
for hour in answer["hours"]:
    base = hour["baseline_eur"]
    shown = "-" if base is None else f"{base:.2f}"
    print(f"{hour['hour_dk']:>4}  {hour['price_eur']:>9.2f}  {shown:>6}")
