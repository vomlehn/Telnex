# Where the checkouts and scratch directories this tree is used with are:
# the directory the main checkout is in, which every Makefile here includes
# this to know. F´, cFS and SBN, tcs-helpers and the ports' lock are found
# beside it.
#
# Found through git, so that a worktree of this tree -- which lies deeper,
# under .claude/worktrees -- finds the same ones the main checkout does,
# rather than looking beside itself and finding nothing. Where this is not a
# git checkout, a release unpacked, it is the directory this tree is in.
#
# tcs-xtce is found here too.

BESIDE_TREE := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))
BESIDE_GIT := $(shell git -C $(BESIDE_TREE) rev-parse \
	--path-format=absolute --git-common-dir 2>/dev/null)
# The main checkout: this tree, unless this is a worktree of it. What lies
# beside it names it, by a path such as ../tcspecial.
BESIDE_MAIN := $(abspath $(if $(BESIDE_GIT),$(BESIDE_GIT)/..,$(BESIDE_TREE)))
BESIDE := $(abspath $(BESIDE_MAIN)/..)

# The lock every run that binds the fixed ports holds -- the simulated-devices
# test, the F´ bridge's, the cFS run -- so that two never run at once, from
# this checkout or one beside it.
TCS_PORTS_LOCK ?= $(BESIDE)/tcs-ports.lock
