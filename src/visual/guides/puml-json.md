# Visual Guide: puml/json (.puml) — Structured JSON / YAML data
Best for: ASTs, config schemas, API payloads, packet headers, protocol frames.
Render:   carrel render diagrams/<name>.puml  ->  diagrams/<name>.svg

JSON variant:
  @startjson
  !include carrel.iuml
  { ... valid JSON ... }
  @endjson

YAML variant:
  @startyaml
  !include carrel.iuml
  key: value
  @endyaml

Highlighting (spotlight specific paths):
  #highlight "key"                     ' top-level key
  #highlight "key" / "nested"          ' nested path — each segment quoted, separated by /
  #highlight "items" / "0" / "type"    ' array element by index string

Pitfalls:
  - #highlight lines go BEFORE the data block (after !include).
  - JSON must be strictly valid: no trailing commas, no comments.
  - Very deep or wide structures blow the ratio — keep depth ≤ 4 and objects ≤ 8 keys;
    use "..." string values to collapse unimportant branches.
  - @startyaml does not support #highlight (JSON only).

Example (diagrams/api-payload.puml):
  @startjson
  !include carrel.iuml
  #highlight "header" / "type"
  #highlight "body" / "payload"
  {
    "header": {
      "version": 1,
      "type": "PREPARE",
      "txn_id": "a3f9"
    },
    "body": {
      "payload": "write key=x val=42",
      "timestamp": 1700000000
    }
  }
  @endjson
