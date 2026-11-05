# Cardhawk

## Reset cut-off
```bash
sqlite3 cardhawk.db "DROP TABLE cm_sealed; DELETE FROM state WHERE key = 'reference_refreshed';"
```

## Connect to PI
```bash
ssh holm@cardhawk.local
```