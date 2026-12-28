Feature: Approval-gated GitWritePort.multi_pack_index_write
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-MULTI-PACK-INDEX-01-1
  Scenario: Denied approval does not write a multi-pack-index
    Given a repository with at least one pack and no multi-pack-index
    When multi_pack_index_write is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .git/objects/pack/multi-pack-index is still absent

  @PD-GIT-MULTI-PACK-INDEX-01-2
  Scenario: Approved multi_pack_index_write writes the index without bitmaps or history rewrite
    Given a local repository with a pack file
    When multi_pack_index_write is called with granted approval
    Then git multi-pack-index write -- runs
    And a multi-pack-index exists under .git/objects/pack
    And HEAD oid is unchanged
    And no --bitmap, --preferred-pack, --force, gc --prune=now, fetch, push, or reset --hard runs

  @PD-GIT-MULTI-PACK-INDEX-01-3
  Scenario: Missing repos and option-like extra names fail honestly
    Given no valid git repository at the given path
    When multi_pack_index_write is called with an empty path or option-like extra names such as --bitmap or --force
    Then the call fails without writing a multi-pack-index
    And HEAD stays unchanged
