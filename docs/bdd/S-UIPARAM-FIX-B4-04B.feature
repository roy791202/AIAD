Feature: Dragging a component uses the live canvas zoom
  As a designer dragging a component on a zoomed canvas,
  I want the drag offset computed from the zoom in effect at each move,
  so that the component keeps tracking the cursor even if the zoom changes mid-drag.

  # Source: docs/requirements-confirmation/ui-parameters/B4-designer-props.json
  #         (UIP-B4-04 props.x/y, decision "modify": 拖曳位移依畫布縮放換算).
  #         Follow-up of B4-04 (roy791202/AIAD#163). Added 2026-12-17 under Epic
  #         PRODUCT-WIRE-20261024. New Backlog Story (no Done Story is edited).
  #
  # Current state (to be changed): beginDesignDrag (apps/sgenaxis-desktop/ui/app.js:14075)
  # snapshots the zoom into designDrag.scale at drag start (:14087
  # scale: Number.isFinite(designZoom) && designZoom > 0 ? designZoom : 1).
  # onDesignPointerMove (:14038) divides the pixel delta by that SNAPSHOT
  # (:14048-14049 dx = (clientX - startX) / (designDrag.scale || 1)), not by the
  # live module-scoped designZoom (the value applied to the board transform at
  # :13226 "scale(" + designZoom + ")"). So if the zoom changes during a drag
  # (e.g. wheel zoom), the offset math keeps using the start-of-drag scale and the
  # component drifts away from the cursor.
  #
  # This Story makes onDesignPointerMove divide by the live designZoom. The at-rest
  # drag math (clamp into Form, then snap — see UIP-B4-02/B4-04) is unchanged; only
  # the scale used for the delta changes from the snapshot to the current zoom.
  # Observable result is node.props.x / y after the pointer move.

  @S-UIPARAM-FIX-B4-04B-1
  Scenario: zoom raised mid-drag moves the component by the live zoom
    Given a component at x 100 being dragged, canvas zoom 1
    And the pointer has moved 40 screen pixels right
    When the canvas zoom changes to 2 and the pointer moves 40 more screen pixels right
    Then the component x reflects the live zoom for the second move (20 board px), not 40

  @S-UIPARAM-FIX-B4-04B-2
  Scenario Outline: the move delta is divided by the current zoom
    Given a component at x 0 being dragged with the live zoom set to <zoom>
    When the pointer moves <screenDx> screen pixels right
    Then the component x is <boardX> board pixels

    Examples: delta / live zoom
      | case          | zoom | screenDx | boardX |
      | zoom out       | 0.5  | 40       | 80     |
      | zoom one-to-one| 1    | 40       | 40     |
      | zoom in        | 2    | 40       | 20     |

  @S-UIPARAM-FIX-B4-04B-3
  Scenario: zoom unchanged through the whole drag behaves as before (regression)
    Given a component at x 100 being dragged, canvas zoom 2 held constant
    When the pointer moves 40 screen pixels right
    Then the component x is 120 board pixels
    And the end-of-drag clamp and snap behave exactly as the current B4-04 tests assert
