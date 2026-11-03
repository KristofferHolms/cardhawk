# Cardhawk

## Reset cut-off
```bash
sqlite3 ~/cardhawk/cardhawk.db "DELETE FROM state WHERE key = 'ebay_since';
```

## Connect to PI
```bash
ssh holm@cardhawk.local
```