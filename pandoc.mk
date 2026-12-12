# How every page pandoc makes in this tree is made, for each Makefile
# with a page rule to include: pandoc_page, below, is the command, and
# PANDOC_HEAD the head it includes, which the rule lists as a
# prerequisite, so that a page is made again when the head changes. A
# directory that builds only its README's page includes readme-page.mk,
# which has the whole Makefile.
#
# The head is tcs-helpers' pages/pandoc-head.html, which the TCS projects
# share: it top-aligns table cells, as the pages docutils makes already
# do, where pandoc's own styles leave them to the browser, which centres
# them. tcs-helpers is the checkout the top Makefile uses: beside this
# tree, unless TCS_HELPERS names another.

# Where this tree and what sits beside it are: see beside.mk.
include $(dir $(lastword $(MAKEFILE_LIST)))beside.mk
TCS_HELPERS ?= $(BESIDE)/tcs-helpers
PANDOC_HEAD = $(TCS_HELPERS)/pages/pandoc-head.html

# A tcs-helpers without the head -- missing, or older than 0.20 -- would
# otherwise stop the build with make's own words, "No rule to make target",
# which do not say what to do.
# Stated only while it is missing, so that make -B, which remakes every
# target with a rule, never runs this one over a head that is there.
ifeq ($(wildcard $(PANDOC_HEAD)),)
$(PANDOC_HEAD):
	@echo "$@ is not there: the pages need tcs-helpers 0.20 or later" \
		"beside this tree, or TCS_HELPERS=<its checkout>; update it" \
		"with git -C $(TCS_HELPERS) pull" >&2
	@false
endif

# The command that makes a page of its own from a markdown file: pandoc's
# --standalone, so that it carries its own head and styling and reads the
# same wherever it is copied to, with the head above; the source's first
# heading made the page's title, with a table of contents under it. The
# rule's first prerequisite is the source and its target the page.
#
#   $(call pandoc_page,TITLE)         with a table of contents
#   $(call pandoc_page,TITLE,no-toc)  without one
pandoc_page = pandoc --standalone --shift-heading-level-by=-1 \
	$(if $(2),,--toc --toc-depth=3 \
		--metadata toc-title="Table of Contents") \
	--include-in-header=$(PANDOC_HEAD) \
	--metadata pagetitle="$(1)" $< -o $@
