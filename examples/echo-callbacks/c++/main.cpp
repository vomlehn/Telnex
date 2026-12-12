/*
 * echo-callbacks, in C++: echoes a configuration file from the methods
 * tcs::config::parse calls on a handler for each part of it as it reads,
 * then checks that the echo matches the file.
 *
 * tcs::config::parse reads a file from the inside out, as the C callbacks
 * do, calling the handler's method for each part once the methods of the
 * parts inside it have been called: each node's before its type's, every
 * section's entries before the file's. Unlike the C callbacks, one handler
 * serves both languages, and what each method returns is a value of its
 * own type -- here a piece, which frees itself -- handed to the method of
 * the part that holds it as that type. No tree is made, and nothing here
 * frees anything. ../../echo-common/echo.rs says what each part's echo
 * holds; ../../echo-common/c/echo.h's C++ section lets the C echo code take
 * C++ values.
 *
 * usage: echo-callbacks FILE.ytcs|FILE.xtcs
 */

#include <exception>
#include <optional>
#include <string>
#include <vector>

#include "echo.h"
#include "tcsmoc-c.h"

namespace config = tcs::config;
using config::Position;
using echo::Piece;

/* The handler: echoes each part as a piece, in one language. */
class Echo {
public:
	/** Makes a handler.
	 *
	 * @param format  The language to echo in. */
	explicit Echo(echo_format format) : format_(format)
	{
	}

	/** Echoes an entry of include.
	 *
	 * @param e   The entry.
	 * @param at  Where it starts, in XML; unused.
	 * @return    Its piece. */
	Piece include(const config::Include &e, std::optional<Position> at)
	{
		(void)at;
		return echo::piece(echo_include(format_, e.subdiagram.c_str(),
		                                e.path.c_str()));
	}

	/** Echoes the exports.
	 *
	 * @param e   The exports.
	 * @param at  Where they start, in XML; unused.
	 * @return    Their piece. */
	Piece exports(const config::Exports &e, std::optional<Position> at)
	{
		(void)at;
		return echo::exports_piece(format_, e);
	}

	/** Echoes an entry of tcspecial.
	 *
	 * @param e   The entry.
	 * @param at  Where it starts, in XML; unused.
	 * @return    Its piece. */
	Piece setting(const config::Setting &e, std::optional<Position> at)
	{
		(void)at;
		return echo::setting_piece(format_, e);
	}

	/** Echoes an entry of device_groups.
	 *
	 * @param g   The entry.
	 * @param at  Where it starts, in XML; unused.
	 * @return    Its piece. */
	Piece group(const config::Group &g, std::optional<Position> at)
	{
		(void)at;
		return echo::piece(echo_group(format_, g.name.c_str(),
		                              g.polling_interval.c_str()));
	}

	/** Echoes a node.
	 *
	 * @param n   The node.
	 * @param at  Where it starts, in XML; unused.
	 * @return    Its piece. */
	Piece node(const config::Node &n, std::optional<Position> at)
	{
		(void)at;
		return echo::node_piece(format_, n);
	}

	/** Echoes a type from its nodes' pieces.
	 *
	 * @param t  The type, and its nodes' pieces.
	 * @return   Its piece. */
	Piece typed(config::TypedParts<Piece> &&t)
	{
		echo::Pieces nodes(t.nodes);
		return echo::piece(
			echo_typed(format_, t.node_type.c_str(), nodes.get()));
	}

	/** Echoes an entry of commands.
	 *
	 * @param c   The entry.
	 * @param at  Where it starts, in XML; unused.
	 * @return    Its piece. */
	Piece command(const config::Command &c, std::optional<Position> at)
	{
		(void)at;
		return echo::piece(
			echo_command(format_, c.from.c_str(), c.sets.c_str()));
	}

	/** Echoes an entry of the editor's nodes.
	 *
	 * @param p   The entry.
	 * @param at  Where it starts, in XML; unused.
	 * @return    Its piece. */
	Piece placed(const config::Placed &p, std::optional<Position> at)
	{
		(void)at;
		return echo::piece(
			echo_placed(format_, p.node.c_str(), p.x, p.y));
	}

	/** Echoes an entry of the editor's set-aside.
	 *
	 * @param a   The entry.
	 * @param at  Where it starts, in XML; unused.
	 * @return    Its piece. */
	Piece aside(const config::Aside &a, std::optional<Position> at)
	{
		(void)at;
		return echo::piece(
			echo_aside(format_, a.node.c_str(), a.concern.c_str()));
	}

	/** Echoes the editor's section from its entries' pieces.
	 *
	 * @param e  The section's pieces.
	 * @return   Its piece. */
	Piece editor(config::EditorParts<Piece, Piece> &&e)
	{
		echo::Pieces nodes(e.nodes), set_aside(e.set_aside);
		return echo::piece(
			echo_editor(format_, nodes.get(), set_aside.get()));
	}

	/** Echoes the whole file from its sections' pieces.
	 *
	 * @param f  The sections' pieces.
	 * @return   The echo. */
	std::string file(config::FileParts<Piece, Piece, Piece, Piece, Piece,
	                                   Piece, Piece> &&f)
	{
		echo::FilePieces pieces;
		pieces.xml_schema_namespace = std::move(f.xml_schema_namespace);
		pieces.xml_schema_location = std::move(f.xml_schema_location);
		pieces.description = std::move(f.description);
		pieces.include = std::move(f.include);
		pieces.exports = std::move(f.exports);
		pieces.tcspecial = std::move(f.tcspecial);
		pieces.device_groups = std::move(f.device_groups);
		pieces.gateways = std::move(f.gateways);
		pieces.vehicle = std::move(f.vehicle);
		pieces.devices = std::move(f.devices);
		pieces.commands = std::move(f.commands);
		pieces.editor = std::move(f.editor);
		return echo::file_echo(format_, pieces);
	}

private:
	echo_format format_; /* the language to echo in */
};

/** Reads a file through the handler, which echoes each part as it is
 * read.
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
		Echo handler(format);
		std::string s =
			config::parse(text,
		                      format == ECHO_YAML ? config::Format::Yaml
		                                          : config::Format::Xml,
		                      handler);
		return echo_copied(s.c_str());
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
	return echo_main("echo-callbacks", argc, argv, echo_text, &refused);
}
