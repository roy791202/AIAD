Feature: Inspector numeric fields accept integer-equivalent writing and reject overflow
  As an architect typing numbers into the Inspector,
  I want "1.0" and "1e3" accepted as the integers they denote, and values beyond
  the safe-integer range rejected,
  so that familiar equivalent writings work and no silent precision loss happens.

  # Source: docs/requirements-confirmation/ui-parameters/B3-arch-inspector.json
  #         (UIP-B3-06 width/height, UIP-B3-11 tokens, UIP-B3-12 timeout)
  #         Follow-up of B3-NUM (roy791202/AIAD#165). Added 2026-12-17 under Epic
  #         PRODUCT-WIRE-20261024. New Backlog Story (no Done Story is edited).
  #
  # Current state (to be changed): the Inspector validators match /^[0-9]+$/ and
  # then apply a per-field minimum:
  #   width/height sizeOrAuto  app.js:8491-8502  (/^[0-9]+$/, n>=1 else auto "")
  #   tokens                   app.js:9827-9832  (/^[0-9]+$/ else keep current)
  #   timeout                  app.js:9873-9879  (blank->600, /^[0-9]+$/ && >=1)
  # So "1.0" and "1e3" are REJECTED (they contain '.' / 'e'), and there is NO
  # upper bound anywhere — "99999999999999999999" passes the regex and is coerced
  # with Number(), losing precision silently.
  #
  # Rules this Story pins (the esml-read path is a separate Story, B3-ESML):
  #   Accept a string iff Number(trimmed) is an integer value (Number.isInteger)
  #   within [field-min, Number.MAX_SAFE_INTEGER]. So "1.0"->1, "1e3"->1000 are
  #   accepted; "1.5" (non-integer value) is still rejected; a value above
  #   Number.MAX_SAFE_INTEGER (9007199254740991) is rejected and the current value
  #   is kept. Per-field minimums and the blank/auto behavior are unchanged:
  #   width/height min 1 (else auto ""), tokens min 0, timeout min 1 (blank->600).
  # Observable result is the node value after the Inspector apply.

  @S-UIPARAM-FIX-B3-NUM2-1
  Scenario Outline: integer-equivalent writings are accepted for width
    Given a selected node and the Inspector width field set to <raw>
    When the Inspector is applied
    Then the node width is <result>

    Examples: "1.0" and "1e3" denote integers; "1.5" does not
      | case                  | raw    | result        |
      | trailing .0           | "1.0"  | 1             |
      | scientific            | "1e3"  | 1000          |
      | scientific small      | "2e1"  | 20            |
      | plain integer         | "120"  | 120           |
      | true decimal rejected | "1.5"  | auto (blank)  |
      | zero still auto       | "0.0"  | auto (blank)  |

  @S-UIPARAM-FIX-B3-NUM2-2
  Scenario Outline: integer-equivalent writings are accepted for tokens
    Given a selected node with inputTokens 7 and the Inspector tokens field set to <raw>
    When the Inspector is applied
    Then inputTokens on the node is <result>

    Examples: tokens accept integer-equivalent writing, min 0
      | case                  | raw    | result |
      | scientific            | "1e3"  | 1000   |
      | trailing .0           | "5.0"  | 5      |
      | zero allowed          | "0"    | 0      |
      | true decimal kept     | "1.5"  | 7      |

  @S-UIPARAM-FIX-B3-NUM2-3
  Scenario Outline: values beyond the safe-integer range are rejected
    Given a selected node with width 120 and the Inspector width field set to <raw>
    When the Inspector is applied
    Then the node width is <result>

    Examples: MAX_SAFE_INTEGER is the upper bound
      | case                      | raw                    | result |
      | exactly max safe          | "9007199254740991"     | 9007199254740991 |
      | one past max safe rejected| "9007199254740992"     | 120 (kept)       |
      | far past max safe rejected| "99999999999999999999" | 120 (kept)       |

  @S-UIPARAM-FIX-B3-NUM2-4
  Scenario: timeout accepts integer-equivalent writing with the existing default
    Given a selected node and the Inspector timeout field set to "1e2"
    When the Inspector is applied
    Then timeoutSeconds on the node is 100

  @S-UIPARAM-FIX-B3-NUM2-5
  Scenario Outline: existing plain-integer behavior is unchanged (regression)
    Given a selected node and the Inspector width field set to <raw>
    When the Inspector is applied
    Then the node width is <result>

    Examples: nothing changes for the cases B3-NUM already handled
      | case            | raw    | result        |
      | plain integer   | "64"   | 64            |
      | blank unchanged | ""     | unchanged (kept) |
      | negative auto   | "-5"   | auto (blank)  |
      | letters auto    | "abc"  | auto (blank)  |
