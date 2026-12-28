# QA Ledger — plugin SAMPSON

Clean-room: ditulis dari `pawn/a_json.inc` (16 native, konstanta
tipe/error) + README Hual/SAMPSON (MIT, v0.2.0, repo archived).
Source C++ tidak dibaca. Mesin JSON crate plugin-json.

Verifikasi: `cargo test -p plugin-sampson --offline` (path
delimiter, tipe, error). Belum lewat host/Pawn asli.

## Native (16/16)

json_parse_file, json_parse_string, json_close, json_get_type,
json_get_node, json_get_bool, json_get_int, json_get_float,
json_get_string, json_get_name, json_get_array,
json_array_count, json_array_at, json_get_last_error,
json_get_last_error_extra, json_get_error_extra_string.
Stock json_get_error_string murni .inc. Forward: tidak ada.

Handle mulai 1 (0 = gagal, persis README json_get_node). File
dari scriptfiles/ dulu lalu path apa adanya. Path delimiter
default '/', segmen numerik mengindeks array.

## Asumsi / batas

- json_get_string nilai non-string ditulis representasi teksnya;
  packed=true BELUM (ABI menulis unpacked), return tetap 1.
- json_get_error_extra_string: detail error terakhir bila errno
  cocok, selain itu teks error stock .inc.
- Node anak adalah salinan; json_close hanya membebaskan handle
  itu (bukan pohon bersama seperti asli).
