/*
 * echo-tree, in C and C++: reads a configuration file into the tree
 * libtcsmoc-c makes of it, echoes the file by walking the tree, then
 * checks that the echo matches the file.
 *
 * tcs_config_parse reads the whole file before anything here sees it, and
 * gives a tree of what it says: each section, and in it each thing as it
 * is written. The walk below goes down that tree, echoing each part as a
 * piece and handing the pieces of a section's parts to the echo of the
 * section, as echo-callbacks' callbacks are handed them by the reader.
 * ../../echo-common/echo.rs says what each part's echo holds, and what the
 * echo cannot reproduce; ../../echo-common/c/echo.c is its C form.
 *
 * usage: echo-tree FILE.ytcs|FILE.xtcs
 *
 * The same source is built as C and as C++.
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "echo.h"
#include "tcsmoc-c.h"

/* The pieces of a list of parts, as the echo code takes them. */
typedef struct pieces {
	void **items;      /* each piece */
	tcs_handles shown; /* the same, as echo.h's functions take them */
} pieces;

/** Makes room for the pieces of a list of parts.
 *
 * @param count  How many parts.
 * @return       The room, every piece still NULL. */
static pieces pieces_for(size_t count)
{
	pieces p;
	p.items = (void **)calloc(count ? count : 1, sizeof *p.items);
	if (p.items == NULL) {
		fputs("echo-tree: out of memory\n", stderr);
		exit(1);
	}
	p.shown.items = p.items;
	p.shown.count = count;
	return p;
}

/** Frees the pieces of a list of parts, and the room for them.
 *
 * @param p  The pieces. */
static void pieces_free(pieces *p)
{
	echo_pieces_free(&p->shown);
	free(p->items);
}

/** Echoes a node.
 *
 * @param format  The language to echo in.
 * @param node    The node.
 * @return        Its piece. */
static echo_piece *node_piece(echo_format format, const tcs_config_node *node)
{
	echo_node_said said;
	said.section = node->section;
	said.name = node->name;
	said.group = node->group;
	said.manufacturer = node->manufacturer;
	said.part = node->part;
	said.datasheet = node->datasheet;
	said.attributes = &node->attributes;
	said.listed = &node->listed;
	said.world_out = &node->world_out;
	said.moc_out = &node->moc_out;
	said.world_in = &node->world_in;
	said.moc_in = &node->moc_in;
	return echo_node_piece(format, &said);
}

/** Echoes each type of a node section, with its nodes.
 *
 * @param format  The language to echo in.
 * @param typed   The types.
 * @param count   How many.
 * @return        A piece for each type. */
static pieces section_pieces(echo_format format, const tcs_config_typed *typed,
                             size_t count)
{
	pieces out = pieces_for(count);
	size_t i, j;
	for (i = 0; i < count; i++) {
		pieces nodes = pieces_for(typed[i].node_count);
		for (j = 0; j < typed[i].node_count; j++)
			nodes.items[j] = node_piece(format, &typed[i].nodes[j]);
		out.items[i] = echo_piece_of(
			echo_typed(format, typed[i].node_type, &nodes.shown));
		pieces_free(&nodes);
	}
	return out;
}

/** Echoes the editor's section.
 *
 * @param format  The language to echo in.
 * @param editor  The section.
 * @return        Its piece. */
static echo_piece *editor_piece(echo_format format,
                                const tcs_config_editor *editor)
{
	pieces nodes = pieces_for(editor->node_count);
	pieces set_aside = pieces_for(editor->set_aside_count);
	echo_piece *piece;
	size_t i;
	for (i = 0; i < editor->node_count; i++) {
		const tcs_config_placed *p = &editor->nodes[i];
		nodes.items[i] =
			echo_piece_of(echo_placed(format, p->node, p->x, p->y));
	}
	for (i = 0; i < editor->set_aside_count; i++) {
		const tcs_config_aside *a = &editor->set_aside[i];
		set_aside.items[i] =
			echo_piece_of(echo_aside(format, a->node, a->concern));
	}
	piece = echo_piece_of(
		echo_editor(format, &nodes.shown, &set_aside.shown));
	pieces_free(&nodes);
	pieces_free(&set_aside);
	return piece;
}

/** Echoes the whole tree, a section at a time.
 *
 * @param format  The language to echo in.
 * @param file    The tree.
 * @return        The echo, from malloc. */
static char *echo_tree(echo_format format, const tcs_config *file)
{
	pieces include = pieces_for(file->include_count);
	pieces tcspecial = pieces_for(file->tcspecial_count);
	pieces groups = pieces_for(file->device_group_count);
	pieces commands = pieces_for(file->command_count);
	pieces gateways, vehicle, devices;
	echo_piece *exports = NULL, *editor = NULL;
	echo_file_said said;
	char *s;
	size_t i;
	for (i = 0; i < file->include_count; i++) {
		const tcs_config_include *e = &file->include[i];
		include.items[i] = echo_piece_of(
			echo_include(format, e->subdiagram, e->path));
	}
	if (file->exports != NULL) {
		const tcs_config_exports *e = file->exports;
		exports = echo_piece_of(echo_exports(format, &e->world_in,
		                                     &e->world_out, &e->moc_in,
		                                     &e->moc_out));
	}
	for (i = 0; i < file->tcspecial_count; i++) {
		const tcs_config_setting *e = &file->tcspecial[i];
		echo_piece *piece = echo_piece_of(
			echo_setting(format, e->key, e->value, &e->mapping));
		piece->key = echo_copied(e->key);
		tcspecial.items[i] = piece;
	}
	for (i = 0; i < file->device_group_count; i++) {
		const tcs_config_group *g = &file->device_groups[i];
		groups.items[i] =
			echo_piece_of(echo_group(format, g->name,
			                         g->polling_interval));
	}
	gateways = section_pieces(format, file->gateways, file->gateway_count);
	vehicle = section_pieces(format, file->vehicle, file->vehicle_count);
	devices = section_pieces(format, file->devices, file->device_count);
	for (i = 0; i < file->command_count; i++) {
		const tcs_config_command *c = &file->commands[i];
		commands.items[i] =
			echo_piece_of(echo_command(format, c->from, c->sets));
	}
	if (file->editor != NULL)
		editor = editor_piece(format, file->editor);

	said.xml_schema_namespace = file->xml_schema_namespace;
	said.xml_schema_location = file->xml_schema_location;
	said.description = file->description;
	said.include = &include.shown;
	said.exports = exports;
	said.has_tcspecial = file->has_tcspecial;
	said.tcspecial = &tcspecial.shown;
	said.device_groups = &groups.shown;
	said.gateways = &gateways.shown;
	said.vehicle = &vehicle.shown;
	said.devices = &devices.shown;
	said.commands = &commands.shown;
	said.editor = editor;
	s = echo_file(format, &said);

	pieces_free(&include);
	echo_piece_free(exports);
	pieces_free(&tcspecial);
	pieces_free(&groups);
	pieces_free(&gateways);
	pieces_free(&vehicle);
	pieces_free(&devices);
	pieces_free(&commands);
	echo_piece_free(editor);
	return s;
}

/** Reads a file into a tree, and echoes the tree.
 *
 * @param format   The file's language.
 * @param text     The file's text.
 * @param context  Unused.
 * @param why      Where why the file is refused is written.
 * @return         The echo, from malloc, or NULL where the file is
 *                 refused. */
static char *echo_text(echo_format format, const char *text, void *context,
                       const char **why)
{
	const tcs_config *file = NULL;
	char *s;
	(void)context;
	if (tcs_config_parse(
		    text,
		    format == ECHO_YAML ? TCS_CONFIG_YAML : TCS_CONFIG_XML,
		    &file) != 0) {
		*why = tcs_last_error();
		return NULL;
	}
	s = echo_tree(format, file);
	tcs_config_free(file);
	return s;
}

/** Echoes the file the command line names, and checks the echo.
 *
 * @param argc  The command line's count.
 * @param argv  The command line.
 * @return      0 where the echo matches the file, and 1 otherwise. */
int main(int argc, char **argv)
{
	return echo_main("echo-tree", argc, argv, echo_text, NULL);
}
