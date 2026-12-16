# Delta encoding

Git's delta encoding format is well documented, but the algorithm for generating it is not.

It takes two byte buffers (`base` and `target`) and writes into an output buffer delta instructions that can be used to reconstruct `target` from `base`.

## The index

First, it creates an `index` from `base`. The index is a map of hash values and offsets that can be used to quickly find matches during the actual encoding. The index is unique to the `base`, but can be re-used for any number of `target` buffers.

TODO: explain the index.

## The encoding

The main loop tracks the following values:
`current_match_len`: The length in bytes of the longest match between `base` and `target` at the current target offset.
`current_match_offset`: The offset into `base` of the longest match between `base` and `target` at the current target offset.
`target_pos`: The offset in the `target` buffer that is being encoded.
`pending_insert_len`: The length of the inset-command that will be added next (if no copy command can be used).
`hash`: The fingerprint hash of the previous 16 bytes from `target_pos`.

Pseudo-code:

initialize `hash` with the first 16 bytes of `target`
`target_pos` = 16
`pending_insert_len` = 0
**Start of the main loop**
`current_match_len` = 0
`current_match_offset` = 0
update the rolling `hash` with the byte at index `target_pos` in `target`.
search the `index` for `base`-offsets that match `hash`.
Iterate over the offsets and count how long the match between `base` and `target` is:
  Update `current_match_offset` and `current_match_len` if a better match is found.
  Stop iterating when a match with at least 4096 bytes is found.
If `current_match_len` < 4, we use an insert command:
  `pending_insert_len` += 1
  `target_pos` += 1
  `current_match_len` = 0
If `current_match_len` >= 4, we use a copy command:
  Check how many of the previous `pending_insert_len` bytes are also covered by the match and update:
  `current_match_offset`, `current_match_len`, `pending_insert_len`, `target_pos`.
  If `pending_insert_len` >= 0:
    Write the inset command for the last `pending_insert_len` bytes to output
    `pending_insert_len` = 0
  Cap `current_match_len` to 0xFFFFFF (16 MiB -1) (maximum size of copy instruction)
  Write the copy command for `current_match_offset` and `current_match_len`.
  `target_pos` += `current_match_len`
  re-seed the `hash` with the last 16 bytes from `target_pos`.
  If output length has reached the user-defined maximum, stop and return an error.
  If `target_pos` > `target_len`: end the loop.
  Return to the start of the loop
If `pending_insert_len` >= 0:
  Write the inset command for the last `pending_insert_len` bytes to output
  `pending_insert_len` = 0
If output length has reached the user-defined maximum, stop and return an error.
End.
