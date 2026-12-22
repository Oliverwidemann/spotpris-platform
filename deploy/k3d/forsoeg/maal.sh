#!/bin/sh
# Måler nedetid under forsøgene: ét kald ca. hver 0,2 s med 1 s timeout.
# Skriver "sekunder statuskode"; 000 betyder intet svar. Stop med Ctrl-C.
while true; do
  code=$(curl -s -o /dev/null -m 1 -w '%{http_code}' http://127.0.0.1:18000/predict)
  echo "$(python3 -I -c 'import time; print(f"{time.time():.2f}")') $code"
  sleep 0.2
done
