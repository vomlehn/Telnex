/*
 * echo-tree, in C++: reads a configuration file into a tree of C++ values
 * with tcs::config::read, echoes the file by walking the tree, then checks
 * that the echo matches the file.
 *
 * tcs::config::read is tcs_config_parse's tree, which ../c/main.c walks,
 * copied into C++ values -- std::string, std::vector, std::optional -- that
 * free themselves, so nothing here frees anything. The walk echoes each
 * part as a piece and hands the pieces of a section's parts to the echo of
 * the section, through the same echo code as the C programs, which
 * ../../echo-common/c/echo.h's C++ section lets take C++ values.
 *
 * usage: echo-tree FILE.ytcs|FILE.xtcs
 */

#include <cstdio>
#include <exception>
#include <string>
#include <vector>

#include "echo.h"
#include "tcsmoc-c.h"

using tcs::config::File;
using tcs::config::Typed;

/** Echoes each type of a node section, with its nodes.
 *
 * @param format  The language to echo in.
 * @param typed   The types.
 * @return        A piece for each type. */
static std::vector<echo::Piece> section_pieces(echo_format format,
                                               const std::vector<Typed> &typed)
{
	std::vector<echo::Piece> out;
	for (const Typed &t : typed) {
		std::vector<echo::Piece> nodes;
		for (const tcs::config::Node &node : t.nodes)
			nodes.push_back(echo::node_piece(format, node));
		echo::Pieces shown(nodes);
		out.push_back(echo::piece(
			echo_typed(format, t.node_type.c_str(), shown.get())));
	}
	return out;
}

/** Echoes the editor's section.
 *
 * @param format  The language to echo in.
 * @param editor  The section.
 * @return        Its piece. */
static echo::Piece editor_piece(echo_format format,
                                const tcs::config::Editor &editor)
{
	std::vector<echo::Piece> nodes, set_aside;
	for (const tcs::config::Placed &p : editor.nodes)
		nodes.push_back(echo::piece(
			echo_placed(format, p.node.c_str(), p.x, p.y)));
	for (const tcs::config::Aside &a : editor.set_aside)
		set_aside.push_back(echo::piece(
			echo_aside(format, a.node.c_str(), a.concern.c_str())));
	echo::Pieces shown_nodes(nodes), shown_aside(set_aside);
	return echo::piece(
		echo_editor(format, shown_nodes.get(), shown_aside.get()));
}

/** Echoes the whole tree, a section at a time.
 *
 * @param format  The language to echo in.
 * @param file    The tree.
 * @return        The echo. */
static std::string echo_tree(echo_format format, const File &file)
{
	echo::FilePieces pieces;
	pieces.xml_schema_namespace = file.xml_schema_namespace;
	pieces.xml_schema_location = file.xml_schema_location;
	pieces.description = file.description;
	for (const tcs::config::Include &e : file.include)
		pieces.include.push_back(echo::piece(echo_include(
			format, e.subdiagram.c_str(), e.path.c_str())));
	if (file.exports)
		pieces.exports = echo::exports_piece(format, *file.exports);
	if (file.tcspecial) {
		pieces.tcspecial.emplace();
		for (const tcs::config::Setting &e : *file.tcspecial)
			pieces.tcspecial->push_back(
				echo::setting_piece(format, e));
	}
	for (const tcs::config::Group &g : file.device_groups)
		pieces.device_groups.push_back(echo::piece(echo_group(
			format, g.name.c_str(), g.polling_interval.c_str())));
	pieces.gateways = section_pieces(format, file.gateways);
	pieces.vehicle = section_pieces(format, file.vehicle);
	pieces.devices = section_pieces(format, file.devices);
	for (const tcs::config::Command &c : file.commands)
		pieces.commands.push_back(echo::piece(
			echo_command(format, c.from.c_str(), c.sets.c_str())));
	if (file.editor)
		pieces.editor = editor_piece(format, *file.editor);
	return echo::file_echo(format, pieces);
}

/** Reads a file into a tree, and echoes the tree.
 *
 * @param format   The file's language.
 * @param text     The file's text.
 * @param context  Where why the file is refused is kept, a std::string.
 * @param why      Where why the file is refused is written.
 * @return         The echo, from malloc, or NULL where the file is
 *                 refused. */
static char *echo_text(echo_format format, const char *text, void *context,
                       const char **why)
{
	std::string &refused = *static_cast<std::string *>(context);
	try {
		File file = tcs::config::read(
			text, format == ECHO_YAML ? tcs::config::Format::Yaml
						  : tcs::config::Format::Xml);
		return echo_copied(echo_tree(format, file).c_str());
	} catch (const std::exception &e) {
		refused = e.what();
		*why = refused.c_str();
		return nullptr;
	}
}

/** Echoes the file the command line names, and checks the echo.
 *
 * @param argc  The command line's count.
 * @param argv  The command line.
 * @return      0 where the echo matches the file, and 1 otherwise. */
int main(int argc, char **argv)
{
	std::string refused;
	return echo_main("echo-tree", argc, argv, echo_text, &refused);
}
