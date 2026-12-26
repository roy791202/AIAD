Feature: The board zone-chip blue uses a design token
  As a maintainer of the board UI theme,
  I want the zone-chip blue to come from a design token like its sibling colors,
  so that the blue is not a hardcoded hex that drifts from the theme.

  # Source: docs/requirements-confirmation/ui-parameters/B2-design-tokens.json line
  #         (zone-chip / status colors). Follow-up of B2-02 (roy791202/AIAD#168),
  #         which tokenized the running status light as --status-running.
  #         Added 2026-12-17 under Epic PRODUCT-WIRE-20261024. New Backlog Story.
  #
  # Current state (to be changed): apps/sgenaxis-desktop/ui/styles.css:2667
  #   .zone-chip[data-zone="blue"] b { color: #6db3f2; }
  # is the only hardcoded #6db3f2 in the whole apps/sgenaxis-desktop tree (no JS
  # sets a zone-chip color inline). Its sibling rules already use tokens:
  #   [data-zone="gray"]  var(--gray)    [data-zone="yellow"] var(--yellow)
  #   [data-zone="red"]   var(--red)     [data-zone="green"]  var(--green)   (:2666-2670)
  # Owner decision (2026-12-17): reuse the existing token --status-running
  # (#56a8ff, styles.css:35), accepting the minor shade shift from #6db3f2. This
  # mirrors the sibling pattern (alias an existing palette color) and the #168
  # running-light lineage.
  #
  # Observable result is the CSS rule text for the blue zone-chip.

  @S-UIPARAM-FIX-B2-02B-1
  Scenario: the blue zone-chip color is a token reference
    Given the stylesheet apps/sgenaxis-desktop/ui/styles.css
    When the rule for .zone-chip[data-zone="blue"] b is read
    Then its color is var(--status-running)
    And the rule contains no hardcoded hex color

  @S-UIPARAM-FIX-B2-02B-2
  Scenario: --status-running resolves to the expected palette value
    Given the :root token block in styles.css
    When --status-running is read
    Then it is defined as #56a8ff

  @S-UIPARAM-FIX-B2-02B-3
  Scenario Outline: the other zone-chip colors are unchanged (regression)
    Given the stylesheet apps/sgenaxis-desktop/ui/styles.css
    When the rule for .zone-chip[data-zone="<zone>"] b is read
    Then its color is <token>

    Examples: siblings keep their existing tokens
      | zone   | token         |
      | gray   | var(--gray)   |
      | yellow | var(--yellow) |
      | red    | var(--red)    |
      | green  | var(--green)  |
