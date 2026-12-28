# QA Ledger — plugin pawn-json

Clean-room: ditulis dari `pawn/json.inc` (43 native + alias
PawnPlus `JSON_array_append`) + README Southclaws/pawn-json
(MIT, v1.2.0). Source plugin asli tidak dibaca.

Verifikasi: `cargo test -p plugin-json --offline` (parser penuh
RFC 8259, roundtrip, error, append/GC/cleanup). Belum diuji lewat
host/Pawn asli.

## Native (43/43 terdaftar)

Parse, ParseFile, SaveFile, Stringify(pretty), NodeType, Object,
Int, Bool, Float, String, Array, Append, Remove, RemoveNode,
RemoveIndex, SetObject, SetArray, SetInt, SetFloat, SetBool,
SetString, GetObject, GetInt, GetFloat, GetBool, GetString,
GetType, GetArray, ArrayLength, ArrayObject, ArrayIterate,
ArrayAppend, ArrayRemove, ArrayRemoveIndex, ArrayClear, Keys,
GetNodeInt, GetNodeFloat, GetNodeBool, GetNodeString, ToggleGC,
Cleanup, CountNodes. Forward: tidak ada di .inc.

## Asumsi tercatat

- Return Get/Set/Parse/Save: 0 sukses, 1 error (README: `if(ret)`).
- Node id mulai 0, Node:-1 invalid; Append menghapus kedua input
  (komentar .inc), tipe beda → -1.
- ArrayIterate: index in/out, naik 1 tiap sukses, 1 = habis.
- ParseFile: path apa adanya, fallback `scriptfiles/<path>`;
  SaveFile: path apa adanya. Pretty = indent 2 spasi.
- Kunci duplikat saat parse/Object: nilai terakhir menang.
- Alias PawnPlus lain (`JSON_parse` dll) adalah `= native` yang
  sama di .inc; hanya `JSON_array_append` (tanpa `=`) yang
  didaftarkan terpisah. Tipe AmxString PawnPlus BELUM (ABI cell).
