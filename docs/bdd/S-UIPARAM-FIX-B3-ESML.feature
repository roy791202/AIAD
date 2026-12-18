Feature: esml import applies the same numeric validation as the Inspector
  As an architect who loads a diagram from an .esml file,
  I want width, height, tokens and timeout read from esml to pass the same
  numeric rules the Inspector enforces,
  so that a wrong value in the file can never enter the scene unchecked.

  # Source: docs/requirements-confirmation/ui-parameters/B3-arch-inspector.json
  #         (UIP-B3-06 width/height, UIP-B3-11 tokens, UIP-B3-12 timeout)
  #         Follow-up of B3-NUM (roy791202/AIAD#165). Added 2026-12-17 under Epic
  #         PRODUCT-WIRE-20261024. New Backlog Story (no Done Story is edited).
  #
  # Current state (to be changed by this Story): the esml import path
  # archDocFromXml() (apps/sgenaxis-desktop/ui/app.js:5765, DOMParser at :5770)
  # coerces node attributes with bare Number():
  #   width/height  app.js:5840-5847   w===""?"":Number(w)||""
  #   timeoutSeconds app.js:5872-5875  t===""?null:Number(t)||0
  #   in/outTokens  app.js:5894-5900   t===""?null:Number(t)||0
  # so it accepts decimals ("1.5"->1.5), scientific ("1e3"->1000) and negatives.
  # The Inspector path applies sizeOrAuto (app.js:8491-8502, /^[0-9]+$/, n>=1)
  # and the tokens/timeout regex rules (app.js:9827-9832, :9873-9879). This Story
  # makes the esml IMPORT path call that SAME shared validator. The split was
  # deliberate: arch-inspector-numbers.test.cjs:4 records that the esml-read rules
  # "另開卡（需要 DOMParser，不在本卡）".
  #
  # DEPENDENCY: this Story depends on S-UIPARAM-FIX-B3-NUM2, which upgrades the one
  # shared numeric validator to accept integer-equivalent writing (Number.isInteger
  # of Number(trim): "1.0"->1, "1e3"->1000) and reject values above
  # Number.MAX_SAFE_INTEGER. esml then inherits exactly that. B3-NUM2 is implemented
  # and merged first; the "1e3" rows below reflect the post-NUM2 shared rule so esml
  # and the Inspector never disagree.
  #
  # Rules this Story pins for the esml-read path (the shared validator, post-NUM2):
  #   width, height  : accept iff Number.isInteger(n) & 1<=n<=MAX_SAFE; else auto ("")
  #   inputTokens, outputTokens : accept iff Number.isInteger(n) & 0<=n<=MAX_SAFE; else field dropped (null)
  #   timeoutSeconds : accept iff Number.isInteger(n) & 1<=n<=MAX_SAFE; blank -> 600; else -> 600
  # So integer-equivalent writings ("1.0","1e3") are accepted; true decimals ("1.5")
  # and negatives are not. Observable result is the node value after load, read back
  # from the parsed archDoc.

  @S-UIPARAM-FIX-B3-ESML-1
  Scenario: A legal integer in esml is read in unchanged
    Given an esml node with width "120", height "32", inputTokens "500", timeoutSeconds "600"
    When the esml is imported
    Then the node reads width 120, height 32, inputTokens 500, timeoutSeconds 600

  @S-UIPARAM-FIX-B3-ESML-2
  Scenario Outline: width and height from esml follow the positive-integer rule
    Given an esml node whose width attribute is <raw>
    When the esml is imported
    Then the node width is <result>

    Examples: width/height accept positive integers only, else auto
      | case                 | raw      | result        |
      | legal min            | "1"      | 1             |
      | legal min+1          | "2"      | 2             |
      | zero becomes auto    | "0"      | auto (blank)  |
      | negative becomes auto| "-5"     | auto (blank)  |
      | decimal becomes auto | "1.5"    | auto (blank)  |
      | integer-equivalent   | "1e3"    | 1000          |
      | blank stays auto     | ""       | auto (blank)  |
      | non-numeric auto     | "abc"    | auto (blank)  |

  @S-UIPARAM-FIX-B3-ESML-3
  Scenario Outline: tokens from esml follow the non-negative-integer rule
    Given an esml node whose inputTokens attribute is <raw>
    When the esml is imported
    Then inputTokens on the node is <result>

    Examples: tokens accept non-negative integers, else the field is dropped
      | case              | raw    | result   |
      | zero is allowed   | "0"    | 0        |
      | positive integer  | "500"  | 500      |
      | negative dropped  | "-1"   | not set (null) |
      | decimal dropped   | "1.5"  | not set (null) |
      | integer-equivalent| "1e3"  | 1000     |
      | blank dropped     | ""     | not set (null) |

  @S-UIPARAM-FIX-B3-ESML-4
  Scenario Outline: timeoutSeconds from esml follow the positive-integer rule with a default
    Given an esml node whose timeoutSeconds attribute is <raw>
    When the esml is imported
    Then timeoutSeconds on the node is <result>

    Examples: timeout accepts positive integers, blank/invalid default to 600
      | case                 | raw      | result |
      | legal min            | "1"      | 1      |
      | typical              | "600"    | 600    |
      | blank defaults        | ""       | 600    |
      | zero defaults         | "0"      | 600    |
      | negative defaults     | "-30"    | 600    |
      | decimal defaults      | "1.5"    | 600    |
      | integer-equivalent    | "1e3"    | 1000   |

  @S-UIPARAM-FIX-B3-ESML-5
  Scenario: A whole esml with mixed legal and illegal values lands cleanly
    Given an esml with one node width "-5", height "40", inputTokens "1.5", timeoutSeconds "0"
    When the esml is imported
    Then that node reads width auto (blank), height 40, inputTokens not set, timeoutSeconds 600
    And no node value is a decimal, a negative number or NaN
