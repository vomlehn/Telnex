/*
 * echo.c -- the echo examples' shared C code: see echo.h, and ../echo.rs,
 * of which this is the C form. Built as C and as C++.
 */

#include "echo.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The indentation of one level of YAML. */
#define YAML_INDENT 2

/* The indentation of one level of XML. */
#define XML_INDENT 4

/* The XML declaration that starts an XML echo: the reader does not keep
 * the input's. */
static const char DECLARATION[] = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

/* Text being written: a string that grows as it is added to. */
typedef struct text {
	char *chars;   /* the text, NUL-terminated; NULL while empty */
	size_t length; /* how many characters it holds */
	size_t size;   /* how many bytes chars has room for */
} text;

/* A name and its echo, which a node's attributes and lists, and the
 * tcspecial section's entries, are put in the order of. */
typedef struct named {
	const char *name; /* the name */
	char *echo;       /* its echo, from malloc */
} named;

/** Says that memory has run out, and ends the program.
 */
static void out_of_memory(void)
{
	fputs("echo: out of memory\n", stderr);
	exit(1);
}

/** Allocates memory, ending the program where there is none.
 *
 * @param size  How many bytes.
 * @return      The memory. */
static void *allocated(size_t size)
{
	void *memory = malloc(size ? size : 1);
	if (memory == NULL)
		out_of_memory();
	return memory;
}

char *echo_copied(const char *s)
{
	char *copy;
	if (s == NULL)
		return NULL;
	copy = (char *)allocated(strlen(s) + 1);
	strcpy(copy, s);
	return copy;
}

/** Adds characters to a text.
 *
 * @param t       The text.
 * @param s       The characters.
 * @param length  How many. */
static void add_n(text *t, const char *s, size_t length)
{
	if (t->length + length + 1 > t->size) {
		size_t size = (t->size ? t->size * 2 : 64);
		char *grown;
		while (size < t->length + length + 1)
			size *= 2;
		grown = (char *)realloc(t->chars, size);
		if (grown == NULL)
			out_of_memory();
		t->chars = grown;
		t->size = size;
	}
	memcpy(t->chars + t->length, s, length);
	t->length += length;
	t->chars[t->length] = '\0';
}

/** Adds a string to a text.
 *
 * @param t  The text.
 * @param s  The string. */
static void add(text *t, const char *s)
{
	add_n(t, s, strlen(s));
}

/** Adds a string to a text and frees it.
 *
 * @param t  The text.
 * @param s  The string, from malloc. */
static void add_freed(text *t, char *s)
{
	add(t, s);
	free(s);
}

/** Adds formatted text to a text, as printf formats it.
 *
 * @param t       The text.
 * @param format  The format.
 * @param ...     What it formats. */
static void add_f(text *t, const char *format, ...)
{
	char small[256];
	va_list args;
	int length;
	va_start(args, format);
	length = vsnprintf(small, sizeof small, format, args);
	va_end(args);
	if (length < 0)
		out_of_memory();
	if ((size_t)length < sizeof small) {
		add_n(t, small, (size_t)length);
	} else {
		char *big = (char *)allocated((size_t)length + 1);
		va_start(args, format);
		vsnprintf(big, (size_t)length + 1, format, args);
		va_end(args);
		add_n(t, big, (size_t)length);
		free(big);
	}
}

/** Takes a text's string, leaving the text empty.
 *
 * @param t  The text.
 * @return   Its string, from malloc: "" where it is empty. */
static char *done(text *t)
{
	char *s = t->chars ? t->chars : echo_copied("");
	t->chars = NULL;
	t->length = t->size = 0;
	return s;
}

/** Adds a text indented, every line but the empty ones.
 *
 * @param t       The text added to.
 * @param s       The text to indent, each line ending in a newline.
 * @param spaces  How many spaces to put before each line. */
static void add_indented(text *t, const char *s, size_t spaces)
{
	while (*s != '\0') {
		const char *end = strchr(s, '\n');
		size_t length = end ? (size_t)(end - s) + 1 : strlen(s);
		size_t i;
		if (!(length == 1 && *s == '\n'))
			for (i = 0; i < spaces; i++)
				add(t, " ");
		add_n(t, s, length);
		s += length;
	}
}

/** Adds a YAML value in double quotes, with \, ", a newline and a tab
 * escaped.
 *
 * @param t  The text.
 * @param s  The value. */
static void add_quoted(text *t, const char *s)
{
	add(t, "\"");
	for (; *s != '\0'; s++) {
		switch (*s) {
		case '\\':
			add(t, "\\\\");
			break;
		case '"':
			add(t, "\\\"");
			break;
		case '\n':
			add(t, "\\n");
			break;
		case '\t':
			add(t, "\\t");
			break;
		default:
			add_n(t, s, 1);
			break;
		}
	}
	add(t, "\"");
}

/** Adds text escaped for XML.
 *
 * @param t          The text added to.
 * @param s          The text to escape.
 * @param attribute  Nonzero for an attribute's value, which escapes "
 *                   too. */
static void add_escaped(text *t, const char *s, int attribute)
{
	for (; *s != '\0'; s++) {
		switch (*s) {
		case '&':
			add(t, "&amp;");
			break;
		case '<':
			add(t, "&lt;");
			break;
		case '>':
			add(t, "&gt;");
			break;
		case '"':
			if (attribute)
				add(t, "&quot;");
			else
				add(t, "\"");
			break;
		default:
			add_n(t, s, 1);
			break;
		}
	}
}

/** Adds an XML element that holds only text, on a line of its own.
 *
 * @param t      The text.
 * @param name   The element's name.
 * @param value  Its text. */
static void add_element(text *t, const char *name, const char *value)
{
	add_f(t, "<%s>", name);
	add_escaped(t, value, 0);
	add_f(t, "</%s>\n", name);
}

/** Adds an XML element that holds other elements.
 *
 * @param t      The text.
 * @param start  The start tag's insides: the name, and any attributes.
 * @param name   The name, for the end tag.
 * @param inner  What it holds, at the left margin; "" makes <a/>. */
static void add_holding(text *t, const char *start, const char *name,
                        const char *inner)
{
	if (*inner == '\0') {
		add_f(t, "<%s/>\n", start);
		return;
	}
	add_f(t, "<%s>\n", start);
	add_indented(t, inner, XML_INDENT);
	add_f(t, "</%s>\n", name);
}

/** Adds a YAML key with a text under it, indented a level.
 *
 * @param t      The text.
 * @param key    The key.
 * @param inner  What is under it. */
static void add_keyed(text *t, const char *key, const char *inner)
{
	add_f(t, "%s:\n", key);
	add_indented(t, inner, YAML_INDENT);
}

/** Adds a list under a name: a YAML key with the entries under it, or an
 * XML element holding them.
 *
 * @param t       The text.
 * @param format  The language.
 * @param name    The name.
 * @param inner   The entries, at the left margin. */
static void add_list(text *t, echo_format format, const char *name,
                     const char *inner)
{
	if (format == ECHO_YAML)
		add_keyed(t, name, inner);
	else
		add_holding(t, name, name, inner);
}

/** Adds a YAML sequence of names in brackets, [a, b], and a newline.
 *
 * @param t      The text.
 * @param names  The names. */
static void add_names(text *t, const tcs_texts *names)
{
	size_t i;
	add(t, "[");
	for (i = 0; i < names->count; i++) {
		if (i > 0)
			add(t, ", ");
		add(t, names->items[i]);
	}
	add(t, "]\n");
}

/** Adds the names under one terminal: a YAML key and its sequence, left
 * out where there are none, or an XML element for each.
 *
 * @param t       The text.
 * @param format  The language.
 * @param word    The terminal: world-in, world-out, moc-in or moc-out.
 * @param names   The names. */
static void add_terminal(text *t, echo_format format, const char *word,
                         const tcs_texts *names)
{
	size_t i;
	if (format == ECHO_YAML) {
		if (names->count > 0) {
			add_f(t, "%s: ", word);
			add_names(t, names);
		}
		return;
	}
	for (i = 0; i < names->count; i++)
		add_element(t, word, names->items[i]);
}

/** Puts two named echoes in the order of their names, for qsort.
 *
 * @param a  One.
 * @param b  The other.
 * @return   Less than, equal to or more than 0, as strcmp says. */
static int by_name(const void *a, const void *b)
{
	return strcmp(((const named *)a)->name, ((const named *)b)->name);
}

/** Adds named echoes in the order of their names, and frees them.
 *
 * @param t      The text.
 * @param each   The echoes.
 * @param count  How many. */
static void add_in_order(text *t, named *each, size_t count)
{
	size_t i;
	if (count > 0)
		qsort(each, count, sizeof *each, by_name);
	for (i = 0; i < count; i++)
		add_freed(t, each[i].echo);
}

echo_piece *echo_piece_of(char *s)
{
	echo_piece *piece = (echo_piece *)allocated(sizeof *piece);
	memset(piece, 0, sizeof *piece);
	piece->text = s;
	return piece;
}

void echo_piece_free(echo_piece *piece)
{
	if (piece == NULL)
		return;
	free(piece->key);
	free(piece->text);
	free(piece->manufacturer);
	free(piece->part);
	free(piece->datasheet);
	free(piece);
}

void echo_pieces_free(const tcs_handles *handles)
{
	size_t i;
	for (i = 0; i < handles->count; i++)
		echo_piece_free((echo_piece *)handles->items[i]);
}

/** Gives a handle's piece.
 *
 * @param handles  The handles.
 * @param i        Which.
 * @return         Its piece. */
static const echo_piece *piece_at(const tcs_handles *handles, size_t i)
{
	return (const echo_piece *)handles->items[i];
}

/** Adds the echo of every piece a set of handles holds.
 *
 * @param t        The text.
 * @param handles  The handles. */
static void add_pieces(text *t, const tcs_handles *handles)
{
	size_t i;
	for (i = 0; i < handles->count; i++)
		add(t, piece_at(handles, i)->text);
}

char *echo_include(echo_format format, const char *subdiagram, const char *path)
{
	text t = {NULL, 0, 0};
	if (format == ECHO_YAML) {
		add(&t, "- { subdiagram: ");
		add_quoted(&t, subdiagram);
		add(&t, ", path: ");
		add_quoted(&t, path);
		add(&t, " }\n");
	} else {
		add(&t, "<include name=\"");
		add_escaped(&t, subdiagram, 1);
		add(&t, "\" path=\"");
		add_escaped(&t, path, 1);
		add(&t, "\"/>\n");
	}
	return done(&t);
}

char *echo_exports(echo_format format, const tcs_texts *world_in,
                   const tcs_texts *world_out, const tcs_texts *moc_in,
                   const tcs_texts *moc_out)
{
	text inner = {NULL, 0, 0};
	text t = {NULL, 0, 0};
	char *s;
	add_terminal(&inner, format, "world-in", world_in);
	add_terminal(&inner, format, "world-out", world_out);
	add_terminal(&inner, format, "moc-in", moc_in);
	add_terminal(&inner, format, "moc-out", moc_out);
	s = done(&inner);
	add_list(&t, format, "exports", s);
	free(s);
	return done(&t);
}

char *echo_setting(echo_format format, const char *key, const char *value,
                   const tcs_pairs *mapping)
{
	text t = {NULL, 0, 0};
	text inner = {NULL, 0, 0};
	named *each;
	size_t i;
	char *s;
	if (value != NULL) {
		if (format == ECHO_YAML) {
			add_f(&t, "%s: ", key);
			add_quoted(&t, value);
			add(&t, "\n");
		} else {
			add_element(&t, key, value);
		}
		return done(&t);
	}
	each = (named *)allocated(mapping->count * sizeof *each);
	for (i = 0; i < mapping->count; i++) {
		text one = {NULL, 0, 0};
		const tcs_pair *pair = &mapping->items[i];
		if (format == ECHO_YAML) {
			add_f(&one, "%s: ", pair->key);
			add_quoted(&one, pair->value);
			add(&one, "\n");
		} else {
			add_element(&one, pair->key, pair->value);
		}
		each[i].name = pair->key;
		each[i].echo = done(&one);
	}
	add_in_order(&inner, each, mapping->count);
	free(each);
	s = done(&inner);
	add_list(&t, format, key, s);
	free(s);
	return done(&t);
}

char *echo_group(echo_format format, const char *name, const char *interval)
{
	text t = {NULL, 0, 0};
	if (format == ECHO_YAML) {
		add(&t, "- name: ");
		add_quoted(&t, name);
		add(&t, "\n  polling_interval: ");
		add_quoted(&t, interval);
		add(&t, "\n");
	} else {
		text inner = {NULL, 0, 0};
		char *s;
		add_element(&inner, "name", name);
		add_element(&inner, "polling_interval", interval);
		s = done(&inner);
		add_holding(&t, "device_groups", "device_groups", s);
		free(s);
	}
	return done(&t);
}

/** Takes a record's next field, as a node holds a record:
 * register=0x00 bytes=2.
 *
 * @param at     Where the rest of the record starts; moved past the
 *               field.
 * @param name   Where the field's name is written, from malloc.
 * @param value  Where its value is written, from malloc.
 * @return       Nonzero where there was a field. */
static int next_field(const char **at, char **name, char **value)
{
	const char *s = *at;
	const char *end;
	const char *equals;
	while (*s == ' ')
		s++;
	if (*s == '\0')
		return 0;
	end = strchr(s, ' ');
	if (end == NULL)
		end = s + strlen(s);
	equals = (const char *)memchr(s, '=', (size_t)(end - s));
	if (equals == NULL)
		equals = end;
	*name = (char *)allocated((size_t)(equals - s) + 1);
	memcpy(*name, s, (size_t)(equals - s));
	(*name)[equals - s] = '\0';
	if (equals < end)
		equals++;
	*value = (char *)allocated((size_t)(end - equals) + 1);
	memcpy(*value, equals, (size_t)(end - equals));
	(*value)[end - equals] = '\0';
	*at = end;
	return 1;
}

/** Echoes a record list: setup, each record with its fields.
 *
 * @param format   The language.
 * @param key      The attribute.
 * @param records  Each record, as a node holds it.
 * @return         The echo. */
static char *record_list(echo_format format, const char *key,
                         const tcs_texts *records)
{
	text t = {NULL, 0, 0};
	size_t i;
	if (format == ECHO_YAML)
		add_f(&t, "%s:\n", key);
	for (i = 0; i < records->count; i++) {
		const char *at = records->items[i];
		char *name;
		char *value;
		text inner = {NULL, 0, 0};
		int first = 1;
		if (format == ECHO_YAML)
			add(&t, "  - { ");
		while (next_field(&at, &name, &value)) {
			if (format == ECHO_YAML) {
				add_f(&t, "%s%s: ", first ? "" : ", ", name);
				add_quoted(&t, value);
			} else {
				add_element(&inner, name, value);
			}
			first = 0;
			free(name);
			free(value);
		}
		if (format == ECHO_YAML) {
			add(&t, " }\n");
		} else {
			char *s = done(&inner);
			add_holding(&t, key, key, s);
			free(s);
		}
	}
	return done(&t);
}

/** Names the word a node's name is written under in a section.
 *
 * @param section  TCS_SECTION_GATEWAYS, _VEHICLE or _DEVICES.
 * @return         gateway, compute or device. */
static const char *node_word(int section)
{
	switch (section) {
	case TCS_SECTION_GATEWAYS:
		return "gateway";
	case TCS_SECTION_VEHICLE:
		return "compute";
	default:
		return "device";
	}
}

char *echo_node(echo_format format, const echo_node_said *said)
{
	const char *word = node_word(said->section);
	size_t count = said->attributes->count + said->listed->count + 1;
	named *each = (named *)allocated(count * sizeof *each);
	size_t n = 0;
	size_t i;
	text inner = {NULL, 0, 0};
	text t = {NULL, 0, 0};
	char *s;
	/* The attributes, the group and the lists, in the order of their
	 * names: each echoed as the language writes it. */
	for (i = 0; i <= said->attributes->count; i++) {
		text one = {NULL, 0, 0};
		const char *key;
		const char *value;
		if (i < said->attributes->count) {
			key = said->attributes->items[i].key;
			value = said->attributes->items[i].value;
		} else if (said->group != NULL) {
			key = "group";
			value = said->group;
		} else {
			break;
		}
		if (format == ECHO_YAML) {
			add_f(&one, "%s: ", key);
			add_quoted(&one, value);
			add(&one, "\n");
		} else {
			add_element(&one, key, value);
		}
		each[n].name = key;
		each[n++].echo = done(&one);
	}
	for (i = 0; i < said->listed->count; i++) {
		const tcs_listed *listed = &said->listed->items[i];
		text one = {NULL, 0, 0};
		size_t j;
		if (tcs_is_record_list(listed->key) == 1) {
			add_freed(&one, record_list(format, listed->key,
			                            &listed->values));
		} else if (format == ECHO_YAML) {
			add_f(&one, "%s: [", listed->key);
			for (j = 0; j < listed->values.count; j++) {
				if (j > 0)
					add(&one, ", ");
				add_quoted(&one, listed->values.items[j]);
			}
			add(&one, "]\n");
		} else {
			for (j = 0; j < listed->values.count; j++)
				add_element(&one, listed->key,
				            listed->values.items[j]);
		}
		each[n].name = listed->key;
		each[n++].echo = done(&one);
	}
	add_in_order(&inner, each, n);
	free(each);
	add_terminal(&inner, format, "world-out", said->world_out);
	add_terminal(&inner, format, "moc-out", said->moc_out);
	add_terminal(&inner, format, "world-in", said->world_in);
	add_terminal(&inner, format, "moc-in", said->moc_in);
	s = done(&inner);
	if (format == ECHO_YAML) {
		add_f(&t, "- %s: %s\n", word, said->name);
		add_indented(&t, s, YAML_INDENT);
	} else {
		text start = {NULL, 0, 0};
		char *opening;
		add_f(&start, "%s name=\"", word);
		add_escaped(&start, said->name, 1);
		add(&start, "\"");
		opening = done(&start);
		add_holding(&t, opening, word, s);
		free(opening);
	}
	free(s);
	return done(&t);
}

echo_piece *echo_node_piece(echo_format format, const echo_node_said *said)
{
	echo_piece *piece = echo_piece_of(echo_node(format, said));
	piece->manufacturer = echo_copied(said->manufacturer);
	piece->part = echo_copied(said->part);
	piece->datasheet = echo_copied(said->datasheet);
	return piece;
}

/** Says whether two strings, either of which may be NULL, are the same.
 *
 * @param a  One.
 * @param b  The other.
 * @return   Nonzero where they are. */
static int same(const char *a, const char *b)
{
	if (a == NULL || b == NULL)
		return a == b;
	return strcmp(a, b) == 0;
}

/** Says whether two nodes are written under the same maker and part.
 *
 * @param a  One node's piece.
 * @param b  The other's.
 * @return   Nonzero where they are. */
static int same_part(const echo_piece *a, const echo_piece *b)
{
	return same(a->manufacturer, b->manufacturer) &&
	       same(a->part, b->part) && same(a->datasheet, b->datasheet);
}

char *echo_typed(echo_format format, const char *node_type,
                 const tcs_handles *nodes)
{
	text inner = {NULL, 0, 0};
	text t = {NULL, 0, 0};
	size_t at = 0;
	char *s;
	while (at < nodes->count) {
		const echo_piece *first = piece_at(nodes, at);
		text run = {NULL, 0, 0};
		char *r;
		if (first->manufacturer == NULL) {
			add(&inner, first->text);
			at++;
			continue;
		}
		if (format == ECHO_YAML && first->datasheet != NULL) {
			add(&run, "- datasheet: ");
			add_quoted(&run, first->datasheet);
			add(&run, "\n");
		}
		while (at < nodes->count &&
		       same_part(piece_at(nodes, at), first)) {
			add(&run, piece_at(nodes, at)->text);
			at++;
		}
		r = done(&run);
		if (format == ECHO_YAML) {
			text part = {NULL, 0, 0};
			char *p;
			add_f(&part, "- part %s:\n", first->part);
			add_indented(&part, r, 2 * YAML_INDENT);
			p = done(&part);
			add_f(&inner, "- manufacturer %s:\n",
			      first->manufacturer);
			add_indented(&inner, p, 2 * YAML_INDENT);
			free(p);
		} else {
			text start = {NULL, 0, 0};
			text part = {NULL, 0, 0};
			char *opening;
			char *p;
			add(&start, "part name=\"");
			add_escaped(&start, first->part, 1);
			add(&start, "\"");
			if (first->datasheet != NULL) {
				add(&start, " datasheet=\"");
				add_escaped(&start, first->datasheet, 1);
				add(&start, "\"");
			}
			opening = done(&start);
			add_holding(&part, opening, "part", r);
			free(opening);
			p = done(&part);
			add(&start, "manufacturer name=\"");
			add_escaped(&start, first->manufacturer, 1);
			add(&start, "\"");
			opening = done(&start);
			add_holding(&inner, opening, "manufacturer", p);
			free(opening);
			free(p);
		}
		free(r);
	}
	s = done(&inner);
	if (format == ECHO_YAML) {
		add_f(&t, "- type %s:\n", node_type);
		add_indented(&t, s, 2 * YAML_INDENT);
	} else {
		text start = {NULL, 0, 0};
		char *opening;
		add(&start, "type name=\"");
		add_escaped(&start, node_type, 1);
		add(&start, "\"");
		opening = done(&start);
		add_holding(&t, opening, "type", s);
		free(opening);
	}
	free(s);
	return done(&t);
}

char *echo_command(echo_format format, const char *from, const char *sets)
{
	text t = {NULL, 0, 0};
	if (format == ECHO_YAML) {
		add(&t, "- { from: ");
		add_quoted(&t, from);
		add(&t, ", sets: ");
		add_quoted(&t, sets);
		add(&t, " }\n");
	} else {
		text inner = {NULL, 0, 0};
		char *s;
		add_element(&inner, "from", from);
		add_element(&inner, "sets", sets);
		s = done(&inner);
		add_holding(&t, "commands", "commands", s);
		free(s);
	}
	return done(&t);
}

char *echo_placed(echo_format format, const char *node, int32_t x, int32_t y)
{
	text t = {NULL, 0, 0};
	if (format == ECHO_YAML) {
		add(&t, "- { node: ");
		add_quoted(&t, node);
		add_f(&t, ", x: %ld, y: %ld }\n", (long)x, (long)y);
	} else {
		add(&t, "<node name=\"");
		add_escaped(&t, node, 1);
		add_f(&t, "\" x=\"%ld\" y=\"%ld\"/>\n", (long)x, (long)y);
	}
	return done(&t);
}

char *echo_aside(echo_format format, const char *node, const char *concern)
{
	text t = {NULL, 0, 0};
	if (format == ECHO_YAML) {
		add(&t, "- { node: ");
		add_quoted(&t, node);
		add(&t, ", concern: ");
		add_quoted(&t, concern);
		add(&t, " }\n");
	} else {
		add(&t, "<node name=\"");
		add_escaped(&t, node, 1);
		add(&t, "\" concern=\"");
		add_escaped(&t, concern, 1);
		add(&t, "\"/>\n");
	}
	return done(&t);
}

char *echo_editor(echo_format format, const tcs_handles *nodes,
                  const tcs_handles *set_aside)
{
	text inner = {NULL, 0, 0};
	text t = {NULL, 0, 0};
	char *s;
	if (nodes->count > 0) {
		text list = {NULL, 0, 0};
		add_pieces(&list, nodes);
		s = done(&list);
		add_list(&inner, format, "nodes", s);
		free(s);
	}
	if (set_aside->count > 0) {
		text list = {NULL, 0, 0};
		add_pieces(&list, set_aside);
		s = done(&list);
		add_list(&inner, format, "set-aside", s);
		free(s);
	}
	s = done(&inner);
	add_list(&t, format, "tcs-cfge", s);
	free(s);
	return done(&t);
}

/** Adds a section of entries, in YAML a sequence under its name and in
 * XML each entry an element of its own, and starts the next section; left
 * out where it has no entries.
 *
 * @param sections  The sections so far: in YAML, a blank line goes
 *                  between them.
 * @param format    The language.
 * @param name      The section's name.
 * @param handles   Each entry's piece. */
static void add_section(text *sections, echo_format format, const char *name,
                        const tcs_handles *handles)
{
	text inner = {NULL, 0, 0};
	char *s;
	if (handles->count == 0)
		return;
	if (format == ECHO_YAML && sections->length > 0)
		add(sections, "\n");
	add_pieces(&inner, handles);
	s = done(&inner);
	if (format == ECHO_YAML)
		add_keyed(sections, name, s);
	else
		add(sections, s);
	free(s);
}

/** Adds a section that holds other things to the sections so far.
 *
 * @param sections  The sections so far.
 * @param format    The language.
 * @param s         The section's echo. */
static void add_whole(text *sections, echo_format format, const char *s)
{
	if (format == ECHO_YAML && sections->length > 0)
		add(sections, "\n");
	add(sections, s);
}

char *echo_file(echo_format format, const echo_file_said *said)
{
	text sections = {NULL, 0, 0};
	text t = {NULL, 0, 0};
	const char *types[3];
	const tcs_handles *typed[3];
	size_t i;
	char *s;
	if (said->description != NULL) {
		if (format == ECHO_YAML) {
			add(&sections, "description: ");
			add_quoted(&sections, said->description);
			add(&sections, "\n");
		} else {
			add_element(&sections, "description",
			            said->description);
		}
	}
	add_section(&sections, format, "include", said->include);
	if (said->exports != NULL)
		add_whole(&sections, format, said->exports->text);
	if (said->has_tcspecial) {
		size_t count = said->tcspecial->count;
		named *each = (named *)allocated(count * sizeof *each);
		text inner = {NULL, 0, 0};
		text section = {NULL, 0, 0};
		for (i = 0; i < count; i++) {
			const echo_piece *piece = piece_at(said->tcspecial, i);
			each[i].name = piece->key;
			each[i].echo = echo_copied(piece->text);
		}
		add_in_order(&inner, each, count);
		free(each);
		s = done(&inner);
		add_list(&section, format, "tcspecial", s);
		free(s);
		s = done(&section);
		add_whole(&sections, format, s);
		free(s);
	}
	add_section(&sections, format, "device_groups", said->device_groups);
	types[0] = "gateways";
	typed[0] = said->gateways;
	types[1] = "vehicle";
	typed[1] = said->vehicle;
	types[2] = "devices";
	typed[2] = said->devices;
	for (i = 0; i < 3; i++) {
		text inner = {NULL, 0, 0};
		text section = {NULL, 0, 0};
		if (typed[i]->count == 0)
			continue;
		add_pieces(&inner, typed[i]);
		s = done(&inner);
		add_list(&section, format, types[i], s);
		free(s);
		s = done(&section);
		add_whole(&sections, format, s);
		free(s);
	}
	add_section(&sections, format, "commands", said->commands);
	if (said->editor != NULL)
		add_whole(&sections, format, said->editor->text);
	s = done(&sections);
	if (format == ECHO_YAML)
		return s;
	{
		text start = {NULL, 0, 0};
		char *opening;
		add(&start, "configuration");
		if (said->xml_schema_namespace != NULL) {
			add(&start, "\n    xmlns:xsi=\"");
			add_escaped(&start, said->xml_schema_namespace, 1);
			add(&start, "\"");
		}
		if (said->xml_schema_location != NULL) {
			add(&start, "\n    xsi:noNamespaceSchemaLocation=\"");
			add_escaped(&start, said->xml_schema_location, 1);
			add(&start, "\"");
		}
		opening = done(&start);
		add_f(&t, "%s\n", DECLARATION);
		add_holding(&t, opening, "configuration", s);
		free(opening);
	}
	free(s);
	return done(&t);
}

/* One line of a file kept for the comparison. */
typedef struct kept_line {
	size_t number; /* its number in the file, counted from one */
	char *text;    /* its text, without its newline, from malloc */
} kept_line;

/* The lines of a file kept for the comparison. */
typedef struct kept_lines {
	kept_line *items; /* each line, from malloc */
	size_t count;     /* how many */
	size_t size;      /* how many items has room for */
} kept_lines;

/** Keeps a line for the comparison.
 *
 * @param kept    The lines kept so far.
 * @param number  The line's number in the file.
 * @param s       Its text.
 * @param length  How long it is, without its newline. */
static void keep(kept_lines *kept, size_t number, const char *s, size_t length)
{
	char *copy;
	if (kept->count == kept->size) {
		size_t size = kept->size ? kept->size * 2 : 64;
		kept_line *grown =
			(kept_line *)realloc(kept->items, size * sizeof *grown);
		if (grown == NULL)
			out_of_memory();
		kept->items = grown;
		kept->size = size;
	}
	copy = (char *)allocated(length + 1);
	memcpy(copy, s, length);
	copy[length] = '\0';
	kept->items[kept->count].number = number;
	kept->items[kept->count++].text = copy;
}

/** Says whether characters are all spaces and tabs.
 *
 * @param s       The characters.
 * @param length  How many.
 * @return        Nonzero where they are. */
static int blank(const char *s, size_t length)
{
	size_t i;
	for (i = 0; i < length; i++)
		if (s[i] != ' ' && s[i] != '\t')
			return 0;
	return 1;
}

/** Takes the comments out of a configuration's text, and every line that
 * held nothing but comments: what the reader does not keep, and so what
 * the echo cannot write. Each line kept keeps its number in the file, so
 * that a difference is reported where it is in the file.
 *
 * @param format  The language the text is in.
 * @param s       The text.
 * @param kept    Where the lines kept are put, which it starts empty. */
static void uncommented(echo_format format, const char *s, kept_lines *kept)
{
	text line = {NULL, 0, 0};
	int commented = 0;
	size_t number = 1;
	while (*s != '\0') {
		if (format == ECHO_YAML) {
			/* A comment in the samples is a line of its own; one
			 * after a value is left in, and so is a difference
			 * the check reports. */
			const char *end = strchr(s, '\n');
			size_t length = end ? (size_t)(end - s) : strlen(s);
			const char *first = s;
			while (*first == ' ' || *first == '\t')
				first++;
			if (*first != '#')
				keep(kept, number, s, length);
			s += length + (end != NULL);
			number++;
			continue;
		}
		if (strncmp(s, "<!--", 4) == 0) {
			/* A comment of several lines makes them one, which
			 * the line it ends on finishes, and is numbered. */
			const char *end = strstr(s + 4, "-->");
			const char *after = end ? end + 3 : s + strlen(s);
			for (; s < after; s++)
				number += (*s == '\n');
			commented = 1;
			continue;
		}
		if (*s == '\n') {
			if (!(commented && blank(line.chars, line.length)))
				keep(kept, number, line.chars ? line.chars : "",
				     line.length);
			line.length = 0;
			commented = 0;
			number++;
		} else {
			add_n(&line, s, 1);
		}
		s++;
	}
	if (line.length > 0 && !(commented && blank(line.chars, line.length)))
		keep(kept, number, line.chars, line.length);
	free(line.chars);
}

/** Gives the length of the line a text starts with, without its newline.
 *
 * @param s  The text.
 * @return   How many characters before the newline, or the end. */
static size_t line_length(const char *s)
{
	const char *end = strchr(s, '\n');
	return end ? (size_t)(end - s) : strlen(s);
}

/** Reads a whole file into memory.
 *
 * @param path  The file.
 * @return      Its text, from malloc, or NULL where it cannot be read. */
static char *read_file(const char *path)
{
	FILE *f = fopen(path, "rb");
	text t = {NULL, 0, 0};
	char buffer[4096];
	size_t got;
	if (f == NULL)
		return NULL;
	while ((got = fread(buffer, 1, sizeof buffer, f)) > 0)
		add_n(&t, buffer, got);
	if (ferror(f)) {
		fclose(f);
		free(t.chars);
		return NULL;
	}
	fclose(f);
	return done(&t);
}

/** Says whether a path ends with a suffix.
 *
 * @param path    The path.
 * @param suffix  The suffix.
 * @return        Nonzero where it does. */
static int ends_with(const char *path, const char *suffix)
{
	size_t p = strlen(path);
	size_t s = strlen(suffix);
	return p >= s && strcmp(path + p - s, suffix) == 0;
}

int echo_main(const char *program, int argc, char **argv,
              char *(*echo)(echo_format format, const char *text, void *context,
                            const char **why),
              void *context)
{
	const char *why = NULL;
	const char *path;
	echo_format format;
	char *input;
	char *echoed;
	kept_lines kept = {NULL, 0, 0};
	const char *a;
	size_t length;
	size_t at = 0;
	size_t echo_line = 0;
	size_t lines = 0;
	int status = 0;
	if (argc != 2) {
		fprintf(stderr,
		        "usage: %s FILE.ytcs|FILE.xtcs\n"
		        "%s needs the one configuration file to echo\n",
		        program, program);
		return 1;
	}
	path = argv[1];
	if (ends_with(path, ".ytcs")) {
		format = ECHO_YAML;
	} else if (ends_with(path, ".xtcs")) {
		format = ECHO_XML;
	} else {
		fprintf(stderr,
		        "%s: %s: a configuration file is named .ytcs, for "
		        "YAML, or .xtcs, for XML, and this is neither\n",
		        program, path);
		return 1;
	}
	input = read_file(path);
	if (input == NULL) {
		fprintf(stderr,
		        "%s: %s cannot be read: check the path, and that the "
		        "file may be read\n",
		        program, path);
		return 1;
	}
	echoed = echo(format, input, context, &why);
	if (echoed == NULL) {
		fprintf(stderr, "%s: %s: %s\n", program, path, why);
		free(input);
		return 1;
	}
	fputs(echoed, stdout);
	for (a = input; *a != '\0'; a += length + (a[length] == '\n')) {
		length = line_length(a);
		lines++;
	}
	uncommented(format, input, &kept);
	for (a = echoed;; a += length + (a[length] == '\n')) {
		const kept_line *line =
			at < kept.count ? &kept.items[at] : NULL;
		length = line_length(a);
		if (*a == '\0' && line == NULL)
			break;
		echo_line++;
		if (*a != '\0' && line != NULL &&
		    length == strlen(line->text) &&
		    memcmp(a, line->text, length) == 0) {
			at++;
			continue;
		}
		fprintf(stderr,
		        "%s: the echo of %s first differs from it at "
		        "line %lu of the file, line %lu of the echo:\n"
		        "  file: %s\n"
		        "  echo: %.*s\n"
		        "The echo writes a file in one fixed layout, which "
		        "examples/echo-common/echo.rs describes, and leaves "
		        "out its comments: write the file in that layout for "
		        "the two to match.\n",
		        program, path,
		        (unsigned long)(line ? line->number : lines + 1),
		        (unsigned long)echo_line, line ? line->text : "",
		        (int)length, a);
		status = 1;
		break;
	}
	for (at = 0; at < kept.count; at++)
		free(kept.items[at].text);
	free(kept.items);
	free(echoed);
	free(input);
	return status;
}
