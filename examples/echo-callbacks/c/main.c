/*
 * echo-callbacks, in C and C++: echoes a configuration file from the
 * callbacks libtcsmoc-c calls for each part of it as it reads, then checks
 * that the echo matches the file.
 *
 * tcs_yaml_parse and tcs_xml_parse read a file from the inside out,
 * calling the handler's callback for each part once the callbacks of the
 * parts inside it have been called: each node's before its type's, every
 * section's entries before the file's. Each callback here echoes its part
 * as a piece, taking the pieces of the parts inside it, which the reader
 * hands it; when the file's callback has run, its piece is the whole
 * file's echo. No tree is made. ../../echo-common/echo.rs says what each
 * part's echo holds, and what the echo cannot reproduce;
 * ../../echo-common/c/echo.c is its C form.
 *
 * usage: echo-callbacks FILE.ytcs|FILE.xtcs
 *
 * The same source is built as C and as C++.
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "echo.h"
#include "tcsmoc-c.h"

/** Hands a piece back to the reader, as a callback's handle.
 *
 * @param made  Where the reader takes the handle.
 * @param s     The piece's echo, from malloc.
 * @return      0, to go on reading. */
static int made_of(void **made, char *s)
{
	*made = echo_piece_of(s);
	return 0;
}

/** Frees a piece the reader never handed on, because the reading
 * stopped first.
 *
 * @param context  Unused.
 * @param made     The piece. */
static void drop(void *context, void *made)
{
	(void)context;
	echo_piece_free((echo_piece *)made);
}

/* ---- YAML ---- */

/** Echoes an entry of include.
 *
 * @param context  Unused.
 * @param parts    The entry.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_include(void *context, const tcs_yaml_include *parts,
                        void **made)
{
	(void)context;
	return made_of(made,
	               echo_include(ECHO_YAML, parts->subdiagram, parts->path));
}

/** Echoes the exports section.
 *
 * @param context  Unused.
 * @param parts    The section.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_exports(void *context, const tcs_yaml_exports *parts,
                        void **made)
{
	(void)context;
	return made_of(made, echo_exports(ECHO_YAML, &parts->world_in,
	                                  &parts->world_out, &parts->moc_in,
	                                  &parts->moc_out));
}

/** Echoes an entry of tcspecial, kept with its name, by which the file's
 * callback puts the entries in order.
 *
 * @param context  Unused.
 * @param parts    The entry.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_setting(void *context, const tcs_yaml_setting *parts,
                        void **made)
{
	echo_piece *piece;
	(void)context;
	piece = echo_piece_of(echo_setting(
		ECHO_YAML, parts->key,
		parts->kind == TCS_YAML_SCALAR ? parts->value : NULL,
		&parts->mapping));
	piece->key = echo_copied(parts->key);
	*made = piece;
	return 0;
}

/** Echoes an entry of device_groups.
 *
 * @param context  Unused.
 * @param parts    The entry.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_group(void *context, const tcs_yaml_group *parts, void **made)
{
	(void)context;
	return made_of(made,
	               echo_group(ECHO_YAML, parts->name,
	                          parts->polling_interval));
}

/** Echoes a node as its piece.
 *
 * @param said    What the node says.
 * @param format  The language to echo in.
 * @param made    Where its piece goes.
 * @return        0. */
static int node_made(const echo_node_said *said, echo_format format,
                     void **made)
{
	*made = echo_node_piece(format, said);
	return 0;
}

/** Echoes a node.
 *
 * @param context  Unused.
 * @param parts    The node.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_node(void *context, const tcs_yaml_node *parts, void **made)
{
	echo_node_said said;
	(void)context;
	said.section = parts->section;
	said.name = parts->name;
	said.group = parts->group;
	said.manufacturer = parts->manufacturer;
	said.part = parts->part;
	said.datasheet = parts->datasheet;
	said.attributes = &parts->attributes;
	said.listed = &parts->listed;
	said.world_out = &parts->world_out;
	said.moc_out = &parts->moc_out;
	said.world_in = &parts->world_in;
	said.moc_in = &parts->moc_in;
	return node_made(&said, ECHO_YAML, made);
}

/** Echoes a type and the nodes the reader hands it.
 *
 * @param context  Unused.
 * @param parts    The type.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_typed(void *context, const tcs_yaml_typed *parts, void **made)
{
	char *s;
	(void)context;
	s = echo_typed(ECHO_YAML, parts->node_type, &parts->nodes);
	echo_pieces_free(&parts->nodes);
	return made_of(made, s);
}

/** Echoes an entry of commands.
 *
 * @param context  Unused.
 * @param parts    The entry.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_command(void *context, const tcs_yaml_command *parts,
                        void **made)
{
	(void)context;
	return made_of(made, echo_command(ECHO_YAML, parts->from, parts->sets));
}

/** Echoes an entry of the editor's nodes.
 *
 * @param context  Unused.
 * @param parts    The entry.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_placed(void *context, const tcs_yaml_placed *parts, void **made)
{
	(void)context;
	return made_of(made,
	               echo_placed(ECHO_YAML, parts->node, parts->x, parts->y));
}

/** Echoes an entry of the editor's set-aside.
 *
 * @param context  Unused.
 * @param parts    The entry.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_aside(void *context, const tcs_yaml_aside *parts, void **made)
{
	(void)context;
	return made_of(made,
	               echo_aside(ECHO_YAML, parts->node, parts->concern));
}

/** Echoes the editor's section from its entries' pieces.
 *
 * @param context  Unused.
 * @param parts    The section.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_editor(void *context, const tcs_yaml_editor *parts, void **made)
{
	char *s;
	(void)context;
	s = echo_editor(ECHO_YAML, &parts->nodes, &parts->set_aside);
	echo_pieces_free(&parts->nodes);
	echo_pieces_free(&parts->set_aside);
	return made_of(made, s);
}

/** Echoes the whole file from its sections' pieces.
 *
 * @param context  Unused.
 * @param parts    The file.
 * @param made     Where its piece goes.
 * @return         0. */
static int yaml_file(void *context, const tcs_yaml_file *parts, void **made)
{
	echo_file_said said;
	char *s;
	(void)context;
	said.xml_schema_namespace = NULL;
	said.xml_schema_location = NULL;
	said.description = parts->description;
	said.include = &parts->include;
	said.exports = (const echo_piece *)parts->exports;
	said.has_tcspecial = parts->has_tcspecial;
	said.tcspecial = &parts->tcspecial;
	said.device_groups = &parts->device_groups;
	said.gateways = &parts->gateways;
	said.vehicle = &parts->vehicle;
	said.devices = &parts->devices;
	said.commands = &parts->commands;
	said.editor = (const echo_piece *)parts->editor;
	s = echo_file(ECHO_YAML, &said);
	echo_pieces_free(&parts->include);
	echo_piece_free((echo_piece *)parts->exports);
	echo_pieces_free(&parts->tcspecial);
	echo_pieces_free(&parts->device_groups);
	echo_pieces_free(&parts->gateways);
	echo_pieces_free(&parts->vehicle);
	echo_pieces_free(&parts->devices);
	echo_pieces_free(&parts->commands);
	echo_piece_free((echo_piece *)parts->editor);
	return made_of(made, s);
}

/* ---- XML ---- */

/** Echoes an <include>.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_include(void *context, const tcs_xml_include *parts, void **made)
{
	(void)context;
	return made_of(made, echo_include(ECHO_XML, parts->name, parts->path));
}

/** Echoes <exports>.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_exports(void *context, const tcs_xml_exports *parts, void **made)
{
	(void)context;
	return made_of(made, echo_exports(ECHO_XML, &parts->world_in,
	                                  &parts->world_out, &parts->moc_in,
	                                  &parts->moc_out));
}

/** Echoes an element of <tcspecial>, kept with its name, by which the
 * file's callback puts the elements in order.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_setting(void *context, const tcs_xml_setting *parts, void **made)
{
	echo_piece *piece;
	(void)context;
	piece = echo_piece_of(
		echo_setting(ECHO_XML, parts->element,
	                     parts->kind == TCS_XML_TEXT ? parts->value : NULL,
	                     &parts->elements));
	piece->key = echo_copied(parts->element);
	*made = piece;
	return 0;
}

/** Echoes a <device_groups>.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_group(void *context, const tcs_xml_group *parts, void **made)
{
	(void)context;
	return made_of(made,
	               echo_group(ECHO_XML, parts->name,
	                          parts->polling_interval));
}

/** Echoes a node.
 *
 * @param context  Unused.
 * @param parts    The node.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_node(void *context, const tcs_xml_node *parts, void **made)
{
	echo_node_said said;
	(void)context;
	said.section = parts->section;
	said.name = parts->name;
	said.group = parts->group;
	said.manufacturer = parts->manufacturer;
	said.part = parts->part;
	said.datasheet = parts->datasheet;
	said.attributes = &parts->attributes;
	said.listed = &parts->listed;
	said.world_out = &parts->world_out;
	said.moc_out = &parts->moc_out;
	said.world_in = &parts->world_in;
	said.moc_in = &parts->moc_in;
	return node_made(&said, ECHO_XML, made);
}

/** Echoes a <type> and the nodes the reader hands it.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_typed(void *context, const tcs_xml_typed *parts, void **made)
{
	char *s;
	(void)context;
	s = echo_typed(ECHO_XML, parts->name, &parts->nodes);
	echo_pieces_free(&parts->nodes);
	return made_of(made, s);
}

/** Echoes a <commands>.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_command(void *context, const tcs_xml_command *parts, void **made)
{
	(void)context;
	return made_of(made, echo_command(ECHO_XML, parts->from, parts->sets));
}

/** Echoes a <node> of the editor's <nodes>.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_placed(void *context, const tcs_xml_placed *parts, void **made)
{
	(void)context;
	return made_of(made,
	               echo_placed(ECHO_XML, parts->name, parts->x, parts->y));
}

/** Echoes a <node> of the editor's <set-aside>.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_aside(void *context, const tcs_xml_aside *parts, void **made)
{
	(void)context;
	return made_of(made, echo_aside(ECHO_XML, parts->name, parts->concern));
}

/** Echoes <tcs-cfge> from its entries' pieces.
 *
 * @param context  Unused.
 * @param parts    The element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_editor(void *context, const tcs_xml_editor *parts, void **made)
{
	char *s;
	(void)context;
	s = echo_editor(ECHO_XML, &parts->nodes, &parts->set_aside);
	echo_pieces_free(&parts->nodes);
	echo_pieces_free(&parts->set_aside);
	return made_of(made, s);
}

/** Echoes the whole file from its sections' pieces.
 *
 * @param context  Unused.
 * @param parts    The <configuration> element.
 * @param made     Where its piece goes.
 * @return         0. */
static int xml_file(void *context, const tcs_xml_file *parts, void **made)
{
	echo_file_said said;
	char *s;
	(void)context;
	said.xml_schema_namespace = parts->xml_schema_namespace;
	said.xml_schema_location = parts->xml_schema_location;
	said.description = parts->description;
	said.include = &parts->include;
	said.exports = (const echo_piece *)parts->exports;
	said.has_tcspecial = parts->has_tcspecial;
	said.tcspecial = &parts->tcspecial;
	said.device_groups = &parts->device_groups;
	said.gateways = &parts->gateways;
	said.vehicle = &parts->vehicle;
	said.devices = &parts->devices;
	said.commands = &parts->commands;
	said.editor = (const echo_piece *)parts->editor;
	s = echo_file(ECHO_XML, &said);
	echo_pieces_free(&parts->include);
	echo_piece_free((echo_piece *)parts->exports);
	echo_pieces_free(&parts->tcspecial);
	echo_pieces_free(&parts->device_groups);
	echo_pieces_free(&parts->gateways);
	echo_pieces_free(&parts->vehicle);
	echo_pieces_free(&parts->devices);
	echo_pieces_free(&parts->commands);
	echo_piece_free((echo_piece *)parts->editor);
	return made_of(made, s);
}

/** Reads a file through the handler for its language, which echoes each
 * part as it is read.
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
	tcs_yaml_handler yaml;
	tcs_xml_handler xml;
	void *file = NULL;
	int read;
	char *s;
	(void)context;
	if (format == ECHO_YAML) {
		yaml.include = yaml_include;
		yaml.exports = yaml_exports;
		yaml.setting = yaml_setting;
		yaml.group = yaml_group;
		yaml.node = yaml_node;
		yaml.typed = yaml_typed;
		yaml.command = yaml_command;
		yaml.placed = yaml_placed;
		yaml.aside = yaml_aside;
		yaml.editor = yaml_editor;
		yaml.file = yaml_file;
		yaml.drop = drop;
		read = tcs_yaml_parse(text, &yaml, NULL, &file);
	} else {
		xml.include = xml_include;
		xml.exports = xml_exports;
		xml.setting = xml_setting;
		xml.group = xml_group;
		xml.node = xml_node;
		xml.typed = xml_typed;
		xml.command = xml_command;
		xml.placed = xml_placed;
		xml.aside = xml_aside;
		xml.editor = xml_editor;
		xml.file = xml_file;
		xml.drop = drop;
		read = tcs_xml_parse(text, &xml, NULL, &file);
	}
	if (read != 0) {
		*why = tcs_last_error();
		return NULL;
	}
	s = ((echo_piece *)file)->text;
	((echo_piece *)file)->text = NULL;
	echo_piece_free((echo_piece *)file);
	return s;
}

/** Echoes the file the command line names, and checks the echo.
 *
 * @param argc  The command line's count.
 * @param argv  The command line.
 * @return      0 where the echo matches the file, and 1 otherwise. */
int main(int argc, char **argv)
{
	return echo_main("echo-callbacks", argc, argv, echo_text, NULL);
}
