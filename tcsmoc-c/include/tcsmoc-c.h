/*
 * tcsmoc-c.h -- tcsmoc for C and C++.
 *
 * What a ground station is built on, behind one header: the vehicle's beacons,
 * the vehicle's data from a gateway node, data up to a gateway node, and
 * commands to the vehicle. The same library the Rust ground programs use --
 * tcsmoc -- so a C or C++ station reads the configuration, counts ports and
 * ages beacons exactly as tcs-moc does.
 *
 * C and C++ alike. The header is C, includable from C++ as it stands; every
 * declaration has C linkage, and nothing in it is C that C++ will not compile.
 * From C++17 on it adds, at its end, what only C++ can use: tcs::config, a
 * configuration read into C++ values or through a handler's methods.
 *
 * Link with libtcsmoc-c.a (or libtcsmoc-c.so), and on Linux with
 * -lpthread -ldl -lm.
 *
 * Conventions, the same for every function:
 *
 *   - Each thing a station holds -- a configuration, a beacon watch, a gateway
 *     node, an uplink, a client -- is a handle, made by an _open (or
 *     _listen) function and freed by the matching _close. A _close of NULL
 *     does nothing.
 *   - A function that makes a handle returns NULL where it cannot; one that
 *     returns int returns 0 for done and -1 for not done. Either way
 *     tcs_last_error() then says what went wrong, in words for a person.
 *   - Strings are UTF-8 and NUL-terminated. A string a function returns
 *     belongs to the handle it came from, and stays good until the next call
 *     on that handle or its _close; copy it to keep it.
 *   - A handle is used from one thread at a time. tcs_last_error() is per
 *     thread.
 *   - Text the library hands back is held in buffers of fixed size, so that
 *     it allocates nothing of its own as a station runs: see the sizes
 *     below. Text too long for its buffer is cut short at a character and
 *     ends "...".
 */

#ifndef TCSMOC_C_H
#define TCSMOC_C_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- The library -------------------------------------------------------- */

/* The size of the buffer tcs_last_error() returns, its NUL included. */
#define TCS_ERROR_BYTES 512

/* The size of each other piece of text the library returns -- what a beacon
 * said, each remark and warning -- its NUL included. */
#define TCS_TEXT_BYTES 256

/* The size of a configuration's digest as text: sixty-four lower-case hex
 * digits, a SHA-256's, and a NUL. */
#define TCS_DIGEST_TEXT_BYTES 65

/* How many remarks, and how many warnings, one beacon pass keeps. A pass that
 * has more to say keeps the first TCS_MAX_REMARKS - 1, and its last says how
 * many more there were: "... and 3 more". */
#define TCS_MAX_REMARKS 8

/** Returns this library's version, as tcspecial's is written.
 *
 * @return  The version, such as "0.1.0"; static, never freed. */
const char *tcs_version(void);

/** Says what went wrong with the last call on this thread that failed.
 *
 * @return  The reason, in words for a person, or "" where no call has
 *          failed; at most TCS_ERROR_BYTES, its NUL included, and good
 *          until the next call on this thread that fails. */
const char *tcs_last_error(void);

/* ---- A configuration ---------------------------------------------------- */

/* A tcspecial configuration, read and checked as the vehicle reads it. */
typedef struct tcs_configuration tcs_configuration;

/** Reads the configuration at path and checks it as the vehicle does.
 *
 * @param path  The configuration file, YAML or XML by its extension.
 * @return      The configuration, or NULL where it cannot be read or the
 *              vehicle would refuse it. */
tcs_configuration *tcs_configuration_open(const char *path);

/** Frees a configuration.
 *
 * @param configuration  The configuration, or NULL to do nothing. */
void tcs_configuration_close(tcs_configuration *configuration);

/** Gives the configuration's digest: what the vehicle announces in every
 * beacon and the answer to a CONNECT.
 *
 * @param configuration  The configuration.
 * @return               The digest, as sixty-four hex digits, or NULL on an
 *                       error. */
const char *tcs_configuration_digest(const tcs_configuration *configuration);

/** Writes what the vehicle and the ground work out of the configuration at
 * path -- its link table, as YAML, after its link digest, as tcs-verify
 * --links prints it -- into out, as snprintf does: as much as fits,
 * NUL-terminated. Call it with out NULL to learn the length.
 *
 * @param path  The configuration file, YAML or XML by its extension.
 * @param out   Where the text is written, or NULL.
 * @param size  How many bytes out holds, its NUL included.
 * @return      The text's length without its NUL, all of it written where
 *              it is less than size; or -1 on an error. */
int64_t tcs_links_of_file(const char *path, char *out, size_t size);

/** Writes the digest of the configuration at path -- what the vehicle
 * flying it announces in every beacon -- into out, without opening it as a
 * station: a configuration with problems still has a digest.
 *
 * @param path  The configuration file, YAML or XML by its extension.
 * @param out   Where the digest is written: TCS_DIGEST_TEXT_BYTES bytes,
 *              sixty-four hex digits and a NUL.
 * @return      0, or -1 on an error. */
int tcs_digest_of_file(const char *path, char *out);

/** Finds the id of a node: its place among the configuration's nodes sorted
 * by name, which is what a node command names.
 *
 * @param configuration  The configuration.
 * @param name           The node's name.
 * @param id             Where the id is written.
 * @return               0, or -1 where there is no such node. */
int tcs_configuration_node_id(const tcs_configuration *configuration,
                              const char *name, uint32_t *id);

/* A station using a configuration is matched with the vehicle for listening
 * while the last beacon its beacon watch has heard, since the configuration
 * was opened, is recent (TCS_STAGE_HEARD), has its restart flag clear and
 * carries the configuration's checksum; and for commanding while, besides, a
 * tcs_client_connect of its own has been answered with that checksum since
 * the match last ended. A beacon with the flag set or another checksum, or
 * one gone overdue, ends both.
 *
 * Until it is matched for listening, a gateway node made from the configuration
 * reads nothing: every datum is dropped and counted, and at the match
 * whatever was already queued is dropped and counted too. Until it is
 * matched for commanding, a client made from it sends nothing but CONNECT,
 * RESTART_ARM and RESTART; every other command fails, unsent, saying the
 * configurations are not yet matched. The match is kept by the beacon watch
 * made from the configuration, so a station that reads data or commands
 * nodes passes its beacons too. The match and the counts are the
 * configuration's, shared by every handle made from it, and may be read
 * from any thread. */

/* What a station has received from the vehicle, data and answers alike:
 * every packet counted once, in one of the last three, which add up to the
 * first. */
typedef struct tcs_counts {
	uint64_t received;  /* every packet */
	uint64_t processed; /* read and handed on */
	/* Not readable with the configuration's definitions. */
	uint64_t malformed;
	/* Dropped because the two ends may not be using the same
	 * configuration. */
	uint64_t mismatched;
} tcs_counts;

/** Says whether the station using this configuration is matched with the
 * vehicle.
 *
 * @param configuration  The configuration.
 * @param listening      Where 1 is written when it is matched for
 *                       listening, 0 when not.
 * @param commanding     Where 1 is written when it is matched for
 *                       commanding, 0 when not.
 * @return               0, or -1 on an error. */
int tcs_configuration_matched(const tcs_configuration *configuration,
                              int *listening, int *commanding);

/** Says what the station using this configuration has received from the
 * vehicle.
 *
 * @param configuration  The configuration.
 * @param counts         Where the counts are written.
 * @return               0, or -1 on an error. */
int tcs_configuration_counts(const tcs_configuration *configuration,
                             tcs_counts *counts);

/* ---- Reading a configuration through callbacks -------------------------- */

/*
 * A configuration file read a piece at a time, as tcsprotocol reads it for
 * every program: the same reader, so a station's own handling of a file is
 * given exactly what the vehicle would be, and a file the vehicle refuses
 * for its shape is refused here, at the same line. A file written as files
 * once were -- nodes not grouped by type, a word since renamed -- is refused
 * before a callback is called, told what to write now.
 *
 * Each language has its own set of callbacks, shaped to it: YAML's say
 * mappings, sequences and scalars, and XML's say elements, attributes and
 * text, each with the line and column its element starts at. A handler is a
 * table of them, one for each thing a file holds, called inner things first:
 * a node's callback before its type's, every type's before the file's.
 *
 * What a callback makes is a handle, a void * the handler chooses -- a
 * struct of its own, an index, NULL -- written to *made. The handle is then
 * handed to the callback of the thing that holds it, in its parts, and
 * belongs to that callback from the moment it is called, whatever it
 * returns. The file's handle is the parse's answer. A handle made and never
 * handed on, because the reading stopped first, is given to the handler's
 * drop, so that nothing a handler made is lost.
 *
 * A callback returns 0 to go on, and anything else to refuse the file: the
 * reading stops, and the parse returns -1 with tcs_last_error() giving the
 * callback's words -- from tcs_handler_refuse(), or "refused" where it gave
 * none -- at the place in the file the reader had got to. A callback left
 * NULL makes NULL, and its handles go to drop, so a handler sets only the
 * callbacks it needs.
 *
 * Everything in a callback's parts other than the handles is the reader's,
 * and good only during the call: copy what is to be kept. Strings are UTF-8
 * and NUL-terminated; a string a file leaves out is NULL. A callback must
 * not throw a C++ exception, nor longjmp out of the parse.
 *
 * Reading a file allocates, as reading one always has: it is for a station
 * starting, never for its loop.
 */

/* Which section a node or a type is in. */
#define TCS_SECTION_GATEWAYS 0 /* gateways */
#define TCS_SECTION_VEHICLE 1  /* vehicle */
#define TCS_SECTION_DEVICES 2  /* devices */

/* Strings, in the order the file writes them. */
typedef struct tcs_texts {
	const char *const *items; /* each string */
	size_t count;             /* how many */
} tcs_texts;

/* A name and the value written beside it: an attribute and its value. */
typedef struct tcs_pair {
	const char *key;   /* the name */
	const char *value; /* the value, as written */
} tcs_pair;

/* Names and values, in the order the file writes them. */
typedef struct tcs_pairs {
	const tcs_pair *items; /* each pair */
	size_t count;          /* how many */
} tcs_pairs;

/* An attribute written as a list: terminators, send, defaults. */
typedef struct tcs_listed {
	const char *key;  /* the attribute */
	tcs_texts values; /* each value, in the order written */
} tcs_listed;

/* Listed attributes, in the order the file writes them. */
typedef struct tcs_listeds {
	const tcs_listed *items; /* each listed attribute */
	size_t count;            /* how many */
} tcs_listeds;

/* Handles a handler made, handed on: each now the callback's. */
typedef struct tcs_handles {
	void *const *items; /* each handle */
	size_t count;       /* how many */
} tcs_handles;

/** Gives the reason the callback being run refuses the file, which the
 * parse then reports at the place it had got to. Called only from a
 * callback, which then returns nonzero.
 *
 * @param why  The reason, in words for the person who wrote the file. */
void tcs_handler_refuse(const char *why);

/** Says whether a node's attribute is a record list: one a file writes as
 * a list of records, each with fields of its own -- an I2C device's setup
 * and reads -- and whose entries a node callback is given in its listed
 * attributes, each record as its fields, "register=0x00 bytes=2".
 * tcsprotocol's list of them, so that a program that writes a
 * configuration need not keep a list of its own.
 *
 * @param attribute  The attribute's name.
 * @return           1 for a record list, 0 for any other attribute, and
 *                   -1 where attribute is NULL or not UTF-8, with
 *                   tcs_last_error() saying which. */
int tcs_is_record_list(const char *attribute);

/* -- YAML -- */

/* An entry of include: `- { subdiagram: zone, path: ../zone }`. */
typedef struct tcs_yaml_include {
	const char *subdiagram; /* the subdiagram's name */
	/* The file, from this file's directory, without its extension. */
	const char *path;
} tcs_yaml_include;

/* The exports section: each terminal's sequence of names. */
typedef struct tcs_yaml_exports {
	tcs_texts world_in;  /* the world-in sequence */
	tcs_texts world_out; /* the world-out sequence */
	tcs_texts moc_in;    /* the moc-in sequence */
	tcs_texts moc_out;   /* the moc-out sequence */
} tcs_yaml_exports;

/* What an entry of the tcspecial section holds. */
#define TCS_YAML_SCALAR 0 /* a scalar: `gateway: radio` */
/* A mapping of scalars: `beacon:` with `send:` and the rest under it. */
#define TCS_YAML_MAPPING 1

/* An entry of the tcspecial section. */
typedef struct tcs_yaml_setting {
	const char *key;   /* the key */
	int kind;          /* TCS_YAML_SCALAR or TCS_YAML_MAPPING */
	const char *value; /* the scalar, for TCS_YAML_SCALAR; else NULL */
	/* The mapping, each key once, for TCS_YAML_MAPPING; else none. */
	tcs_pairs mapping;
} tcs_yaml_setting;

/* An entry of device_groups: `- { name: zone_temps, interval: 1 s }`. */
typedef struct tcs_yaml_group {
	const char *name;     /* the name scalar */
	const char *polling_interval; /* the scalar, as written */
} tcs_yaml_group;

/* A node: a mapping under its type's entry, `- device: temp_1` and the
 * rest of its keys. */
typedef struct tcs_yaml_node {
	int section;           /* TCS_SECTION_GATEWAYS, _VEHICLE or _DEVICES */
	const char *node_type; /* its type, from its entry's key */
	/* Its maker, "ti" or "unknown"; NULL for a type that is not
	 * hardware. */
	const char *manufacturer;
	/* Its part number, "ina226" or "unk-1"; NULL for a type that is
	 * not hardware. */
	const char *part;
	/* The datasheet its part's entry gives, or NULL. */
	const char *datasheet;
	const char *name;     /* the scalar under its section's word */
	const char *group;    /* the group scalar, or NULL */
	tcs_pairs attributes; /* every other scalar: its attributes */
	tcs_listeds listed;   /* each attribute written as a list */
	tcs_texts world_out;  /* the world-out sequence: node.name each */
	tcs_texts moc_out;    /* the moc-out sequence */
	tcs_texts world_in;   /* the world-in sequence: names arrived by */
	tcs_texts moc_in;     /* the moc-in sequence */
} tcs_yaml_node;

/* An entry of a node section: `type i2c` and the sequence of its nodes. */
typedef struct tcs_yaml_typed {
	int section;           /* TCS_SECTION_GATEWAYS, _VEHICLE or _DEVICES */
	const char *key;       /* the key, as written: "type i2c" */
	const char *node_type; /* the type it names: "i2c" */
	tcs_handles nodes;     /* what was made of each node, in order */
} tcs_yaml_typed;

/* An entry of commands: `- { from: gateway, sets: heater.setpoint }`. */
typedef struct tcs_yaml_command {
	const char *from; /* the gateway node the command arrives on */
	const char *sets; /* node.attribute */
} tcs_yaml_command;

/* An entry of the editor's nodes: `- { node: temp_1, x: 34, y: 34 }`. */
typedef struct tcs_yaml_placed {
	const char *node; /* the node */
	int32_t x;        /* across */
	int32_t y;        /* down */
} tcs_yaml_placed;

/* An entry of the editor's set-aside: `- { node: s, concern: unread }`. */
typedef struct tcs_yaml_aside {
	const char *node;    /* the node */
	const char *concern; /* what the editor no longer says of it */
} tcs_yaml_aside;

/* The tcs-cfge section. */
typedef struct tcs_yaml_editor {
	tcs_handles nodes;     /* what was made of each entry of nodes */
	tcs_handles set_aside; /* what was made of each entry of set-aside */
} tcs_yaml_editor;

/* The file: a mapping of sections. */
typedef struct tcs_yaml_file {
	const char *description;   /* the description scalar, or NULL */
	tcs_handles include;       /* what was made of each include entry */
	void *exports;             /* what was made of exports, or NULL */
	int has_tcspecial;         /* whether it has a tcspecial section */
	tcs_handles tcspecial;     /* what was made of each of its entries */
	tcs_handles device_groups; /* what was made of each group */
	tcs_handles gateways;      /* what was made of each gateways entry */
	tcs_handles vehicle;       /* what was made of each vehicle entry */
	tcs_handles devices;       /* what was made of each devices entry */
	tcs_handles commands;      /* what was made of each command */
	void *editor;              /* what was made of tcs-cfge, or NULL */
} tcs_yaml_file;

/* A YAML handler: a callback for each thing a file holds, each given the
 * handler's context, the thing's parts and where to put what it makes. */
typedef struct tcs_yaml_handler {
	int (*include)(void *context, const tcs_yaml_include *parts,
	               void **made);
	int (*exports)(void *context, const tcs_yaml_exports *parts,
	               void **made);
	int (*setting)(void *context, const tcs_yaml_setting *parts,
	               void **made);
	int (*group)(void *context, const tcs_yaml_group *parts, void **made);
	int (*node)(void *context, const tcs_yaml_node *parts, void **made);
	int (*typed)(void *context, const tcs_yaml_typed *parts, void **made);
	int (*command)(void *context, const tcs_yaml_command *parts,
	               void **made);
	int (*placed)(void *context, const tcs_yaml_placed *parts, void **made);
	int (*aside)(void *context, const tcs_yaml_aside *parts, void **made);
	int (*editor)(void *context, const tcs_yaml_editor *parts, void **made);
	int (*file)(void *context, const tcs_yaml_file *parts, void **made);
	/* Frees a handle never handed on; NULL where there is nothing to
	 * free. */
	void (*drop)(void *context, void *made);
} tcs_yaml_handler;

/** Reads a YAML configuration's text through a handler.
 *
 * @param text     The file's text, NUL-terminated.
 * @param handler  The callbacks.
 * @param context  What each callback is given first.
 * @param file     Where the file callback's handle is written.
 * @return         0, or -1 where the text is not YAML, is not in a
 *                 configuration's shape, or a callback refused it;
 *                 tcs_last_error() then says why, with the path of keys
 *                 and the line. */
int tcs_yaml_parse(const char *text, const tcs_yaml_handler *handler,
                   void *context, void **file);

/* -- XML -- */

/* Where an element starts in the file. */
typedef struct tcs_position {
	size_t line;   /* the line, counted from one */
	size_t column; /* the column of its <, in characters from one */
} tcs_position;

/* An <include name="zone" path="../zone"/>. */
typedef struct tcs_xml_include {
	const char *name; /* the name attribute: the subdiagram's name */
	const char *path; /* the path attribute */
	tcs_position at;  /* where it starts */
} tcs_xml_include;

/* <exports>: the text of each element it holds, by terminal. */
typedef struct tcs_xml_exports {
	tcs_texts world_in;  /* each <world-in>'s text */
	tcs_texts world_out; /* each <world-out>'s text */
	tcs_texts moc_in;    /* each <moc-in>'s text */
	tcs_texts moc_out;   /* each <moc-out>'s text */
	tcs_position at;     /* where it starts */
} tcs_xml_exports;

/* What an element of <tcspecial> holds. */
#define TCS_XML_TEXT 0 /* text: <gateway>radio</gateway> */
/* Elements, each with text: <beacon> holding <send> and the rest. */
#define TCS_XML_ELEMENTS 1

/* An element of <tcspecial>. */
typedef struct tcs_xml_setting {
	const char *element; /* the element's name */
	int kind;            /* TCS_XML_TEXT or TCS_XML_ELEMENTS */
	const char *value;   /* the text, for TCS_XML_TEXT; else NULL */
	/* Each element and its text, each name once, for
	 * TCS_XML_ELEMENTS; else none. */
	tcs_pairs elements;
	tcs_position at; /* where it starts */
} tcs_xml_setting;

/* A <device_groups>, which is one group. */
typedef struct tcs_xml_group {
	const char *name;     /* the <name>'s text */
	const char *polling_interval; /* the element's text, as written */
	tcs_position at;      /* where it starts */
} tcs_xml_group;

/* A node: an element named for its section, <device name="temp_1">, and
 * the elements it holds. */
typedef struct tcs_xml_node {
	int section;           /* TCS_SECTION_GATEWAYS, _VEHICLE or _DEVICES */
	const char *node_type; /* its type, from the <type> it is in */
	/* Its maker, "ti" or "unknown"; NULL for a type that is not
	 * hardware. */
	const char *manufacturer;
	/* Its part number, "ina226" or "unk-1"; NULL for a type that is
	 * not hardware. */
	const char *part;
	/* The datasheet its part's entry gives, or NULL. */
	const char *datasheet;
	const char *name;     /* the name attribute */
	const char *group;    /* the <group>'s text, or NULL */
	tcs_pairs attributes; /* every other element with text */
	tcs_listeds listed;   /* each attribute written as a list */
	tcs_texts world_out;  /* each <world-out>'s text */
	tcs_texts moc_out;    /* each <moc-out>'s text */
	tcs_texts world_in;   /* each <world-in>'s text */
	tcs_texts moc_in;     /* each <moc-in>'s text */
	tcs_position at;      /* where it starts */
} tcs_xml_node;

/* A <type name="i2c"> of a node section, and its nodes. */
typedef struct tcs_xml_typed {
	int section;       /* TCS_SECTION_GATEWAYS, _VEHICLE or _DEVICES */
	const char *name;  /* the name attribute: the type */
	tcs_handles nodes; /* what was made of each node, in order */
	tcs_position at;   /* where it starts */
} tcs_xml_typed;

/* A <commands>, which is one binding. */
typedef struct tcs_xml_command {
	const char *from; /* the <from>'s text */
	const char *sets; /* the <sets>'s text: node.attribute */
	tcs_position at;  /* where it starts */
} tcs_xml_command;

/* A <node name="temp_1" x="34" y="34"/> of the editor's <nodes>. */
typedef struct tcs_xml_placed {
	const char *name; /* the name attribute */
	int32_t x;        /* the x attribute */
	int32_t y;        /* the y attribute */
	tcs_position at;  /* where it starts */
} tcs_xml_placed;

/* A <node name="s" concern="unread"/> of the editor's <set-aside>. */
typedef struct tcs_xml_aside {
	const char *name;    /* the name attribute */
	const char *concern; /* the concern attribute */
	tcs_position at;     /* where it starts */
} tcs_xml_aside;

/* <tcs-cfge>. */
typedef struct tcs_xml_editor {
	tcs_handles nodes;     /* what was made of each <node> of <nodes> */
	tcs_handles set_aside; /* what was made of each of <set-aside> */
	tcs_position at;       /* where it starts */
} tcs_xml_editor;

/* The <configuration> element: its attributes and its sections. */
typedef struct tcs_xml_file {
	const char *xml_schema_namespace; /* xmlns:xsi, or NULL */
	/* Xsi:noNamespaceSchemaLocation, or NULL. */
	const char *xml_schema_location;
	const char *description;   /* the <description>'s text, or NULL */
	tcs_handles include;       /* what was made of each <include> */
	void *exports;             /* what was made of <exports>, or NULL */
	int has_tcspecial;         /* whether the file has <tcspecial> */
	tcs_handles tcspecial;     /* what was made of each of its elements */
	tcs_handles device_groups; /* what was made of each group */
	tcs_handles gateways;      /* what was made of each <type> of them */
	tcs_handles vehicle;       /* what was made of each <type> of them */
	tcs_handles devices;       /* what was made of each <type> of them */
	tcs_handles commands;      /* what was made of each <commands> */
	void *editor;              /* what was made of <tcs-cfge>, or NULL */
	tcs_position at;           /* where <configuration> starts */
} tcs_xml_file;

/* An XML handler: as a YAML handler, with XML's parts. */
typedef struct tcs_xml_handler {
	int (*include)(void *context, const tcs_xml_include *parts,
	               void **made);
	int (*exports)(void *context, const tcs_xml_exports *parts,
	               void **made);
	int (*setting)(void *context, const tcs_xml_setting *parts,
	               void **made);
	int (*group)(void *context, const tcs_xml_group *parts, void **made);
	int (*node)(void *context, const tcs_xml_node *parts, void **made);
	int (*typed)(void *context, const tcs_xml_typed *parts, void **made);
	int (*command)(void *context, const tcs_xml_command *parts,
	               void **made);
	int (*placed)(void *context, const tcs_xml_placed *parts, void **made);
	int (*aside)(void *context, const tcs_xml_aside *parts, void **made);
	int (*editor)(void *context, const tcs_xml_editor *parts, void **made);
	int (*file)(void *context, const tcs_xml_file *parts, void **made);
	/* Frees a handle never handed on; NULL where there is nothing to
	 * free. */
	void (*drop)(void *context, void *made);
} tcs_xml_handler;

/** Reads an XML configuration's text through a handler.
 *
 * @param text     The file's text, NUL-terminated.
 * @param handler  The callbacks.
 * @param context  What each callback is given first.
 * @param file     Where the file callback's handle is written.
 * @return         0, or -1 where the text is not XML, is not in a
 *                 configuration's shape, or a callback refused it;
 *                 tcs_last_error() then says why, with the line and
 *                 column. */
int tcs_xml_parse(const char *text, const tcs_xml_handler *handler,
                  void *context, void **file);

/* -- A configuration as a tree -- */

/*
 * A configuration file read whole into a tree, by the same reader: what the
 * file says, the same from either language, each section and in it each
 * thing as it is written -- a node's lists apart from its attributes, and
 * its attributes in the order written. Python's tcsprotocol.handler.tree is
 * the same tree. Where only some of a file is wanted, or it is to be made
 * into something of a program's own as it is read, the callbacks above
 * suit better; the tree suits a program that looks across the whole file.
 *
 * The tree, and every string and array in it, is the library's, and good
 * until tcs_config_free. Nothing in it changes once it is made, so it may
 * be read from several threads at once, and is freed once, when none still
 * reads it. Arrays are a pointer and a count; a count of 0 is an empty
 * array, whose pointer is not to be read. A string a file leaves out is
 * NULL.
 *
 * Reading a file allocates, as reading one always has: it is for a station
 * starting, never for its loop.
 */

/* Which language a configuration's text is in. */
#define TCS_CONFIG_YAML 0 /* YAML, a .ytcs file */
#define TCS_CONFIG_XML 1  /* XML, a .xtcs file */

/* What an entry of the tcspecial section holds. */
#define TCS_CONFIG_VALUE 0 /* a value: `gateway: radio` */
/* Values under names: `beacon:` with `send:` and the rest under it. */
#define TCS_CONFIG_MAPPING 1

/* An include: a subdiagram and the file it is read from. */
typedef struct tcs_config_include {
	const char *subdiagram; /* the subdiagram's name */
	/* The file, from this file's directory, without its extension. */
	const char *path;
} tcs_config_include;

/* The exports: the names under each terminal. */
typedef struct tcs_config_exports {
	tcs_texts world_in;  /* the names under world-in */
	tcs_texts world_out; /* under world-out */
	tcs_texts moc_in;    /* under moc-in */
	tcs_texts moc_out;   /* under moc-out */
} tcs_config_exports;

/* An entry of the tcspecial section. */
typedef struct tcs_config_setting {
	const char *key;   /* its name */
	int kind;          /* TCS_CONFIG_VALUE or TCS_CONFIG_MAPPING */
	const char *value; /* the value, for TCS_CONFIG_VALUE; else NULL */
	/* The names and values, each name once, for TCS_CONFIG_MAPPING;
	 * else none. */
	tcs_pairs mapping;
} tcs_config_setting;

/* A device group. */
typedef struct tcs_config_group {
	const char *name;     /* its name */
	const char *polling_interval; /* as written */
} tcs_config_group;

/* A node. */
typedef struct tcs_config_node {
	/* TCS_SECTION_GATEWAYS, _VEHICLE or _DEVICES. */
	int section;
	const char *node_type; /* its type */
	/* Its maker, "ti" or "unknown"; NULL for a type that is not
	 * hardware. */
	const char *manufacturer;
	/* Its part number, "ina226" or "unk-1"; NULL for a type that is
	 * not hardware. */
	const char *part;
	const char *datasheet; /* the datasheet its part gives, or NULL */
	const char *name;      /* its name */
	const char *group;     /* its group, or NULL */
	tcs_pairs attributes;  /* its attributes, in the order written */
	/* Each attribute written as a list, a record list's records as
	 * their fields: see tcs_is_record_list. */
	tcs_listeds listed;
	tcs_texts world_out; /* its world-out links: node.name each */
	tcs_texts moc_out;   /* its moc-out links */
	tcs_texts world_in;  /* its world-in names */
	tcs_texts moc_in;    /* its moc-in names */
} tcs_config_node;

/* A type of a node section, and its nodes. */
typedef struct tcs_config_typed {
	/* TCS_SECTION_GATEWAYS, _VEHICLE or _DEVICES. */
	int section;
	const char *node_type;        /* the type */
	const tcs_config_node *nodes; /* its nodes, in the order written */
	size_t node_count;            /* how many */
} tcs_config_typed;

/* A command binding. */
typedef struct tcs_config_command {
	const char *from; /* the gateway node the command arrives on */
	const char *sets; /* what it sets: node.attribute */
} tcs_config_command;

/* Where the editor drew a node. */
typedef struct tcs_config_placed {
	const char *node; /* the node */
	int32_t x;        /* across */
	int32_t y;        /* down */
} tcs_config_placed;

/* A concern the editor set aside for a node. */
typedef struct tcs_config_aside {
	const char *node;    /* the node */
	const char *concern; /* the concern */
} tcs_config_aside;

/* The editor's tcs-cfge section. */
typedef struct tcs_config_editor {
	const tcs_config_placed *nodes;    /* where each node was drawn */
	size_t node_count;                 /* how many */
	const tcs_config_aside *set_aside; /* the concerns set aside */
	size_t set_aside_count;            /* how many */
} tcs_config_editor;

/* A whole configuration file. */
typedef struct tcs_config {
	const char *xml_schema_namespace;  /* XML's xmlns:xsi, or NULL */
	const char *xml_schema_location;   /* XML's schema, or NULL */
	const char *description;           /* the description, or NULL */
	const tcs_config_include *include; /* the includes */
	size_t include_count;              /* how many */
	const tcs_config_exports *exports; /* the exports, or NULL */
	int has_tcspecial;                 /* whether it has tcspecial */
	/* Its entries, in the order written. */
	const tcs_config_setting *tcspecial;
	size_t tcspecial_count;                /* how many */
	const tcs_config_group *device_groups; /* the device groups */
	size_t device_group_count;             /* how many */
	const tcs_config_typed *gateways;      /* the types of gateways */
	size_t gateway_count;                  /* how many */
	const tcs_config_typed *vehicle;       /* the types of vehicle */
	size_t vehicle_count;                  /* how many */
	const tcs_config_typed *devices;       /* the types of devices */
	size_t device_count;                   /* how many */
	const tcs_config_command *commands;    /* the command bindings */
	size_t command_count;                  /* how many */
	/* The editor's section, or NULL. */
	const tcs_config_editor *editor;
} tcs_config;

/** Reads a configuration's text into a tree.
 *
 * @param text    The file's text, NUL-terminated.
 * @param format  TCS_CONFIG_YAML or TCS_CONFIG_XML, as its extension says.
 * @param file    Where the tree is written.
 * @return        0, or -1 where the text is not in the language, is not in
 *                a configuration's shape, or format is neither;
 *                tcs_last_error() then says why, and where in the file. */
int tcs_config_parse(const char *text, int format, const tcs_config **file);

/** Frees a tree tcs_config_parse made, and everything in it.
 *
 * @param file  The tree, or NULL to do nothing. */
void tcs_config_free(const tcs_config *file);

/* -- A simulator file, in YAML -- */

/*
 * A simulator file is read the same way, through its own callbacks: the
 * sections of settings, the groups, the simulated devices by type, and,
 * in YAML, the world -- its physical components by type and their
 * connections -- and the editor's places and pages. Each setting is given
 * as the words the file wrote: what they may be is the simulator's to say.
 */

/* Which section of settings: tcspecial, tcs-sim or gateway. */
#define TCS_SETTINGS_TCSPECIAL 0 /* tcspecial */
#define TCS_SETTINGS_TCS_SIM 1   /* tcs-sim */
#define TCS_SETTINGS_GATEWAY 2   /* gateway */

/* A section of settings: tcspecial, tcs-sim or gateway. */
typedef struct tcs_sim_yaml_settings {
	int section;        /* TCS_SETTINGS_TCSPECIAL, _TCS_SIM or _GATEWAY */
	tcs_pairs settings; /* each setting and its scalar, each once */
} tcs_sim_yaml_settings;

/* An entry of simulated_device_groups: `- group: zone_temps` and the
 * rest of its keys. */
typedef struct tcs_sim_yaml_group {
	const char *name;   /* the scalar under group */
	tcs_pairs settings; /* every other key and its scalar */
} tcs_sim_yaml_group;

/* A simulated device: `- device: temp_1` and the rest of its keys. */
typedef struct tcs_sim_yaml_device {
	const char *device_type; /* its type, from its entry's key */
	/* Its maker, "ti" or "unknown"; NULL for a type that is not
	 * hardware. */
	const char *manufacturer;
	/* Its part number, "ina226" or "unk-1"; NULL for a type that is
	 * not hardware. */
	const char *part;
	const char *name;   /* the scalar under device */
	tcs_pairs settings; /* every other key and its scalar */
} tcs_sim_yaml_device;

/* An entry of simulated_devices: `type network` and its devices. */
typedef struct tcs_sim_yaml_device_type {
	const char *key;         /* the key, as written: "type network" */
	const char *device_type; /* the type it names: "network" */
	tcs_handles devices;     /* what was made of each device */
} tcs_sim_yaml_device_type;

/* A physical component: `- component: zone` and the rest of its keys. */
typedef struct tcs_sim_yaml_component {
	const char *component_type; /* its type, from its entry's key */
	const char *name;           /* the scalar under component */
	tcs_pairs settings;         /* every other key and its scalar */
} tcs_sim_yaml_component;

/* An entry of the physical model's components: `type heater` and its
 * components. */
typedef struct tcs_sim_yaml_component_type {
	const char *key;            /* the key, as written: "type heater" */
	const char *component_type; /* the type it names: "heater" */
	tcs_handles components;     /* what was made of each component */
} tcs_sim_yaml_component_type;

/* An entry of the physical model's connections. */
typedef struct tcs_sim_yaml_connection {
	const char *from; /* an output: heater_1.heat */
	const char *to;   /* an input: zone.heat */
} tcs_sim_yaml_connection;

/* The world section. */
typedef struct tcs_sim_yaml_world {
	const char *ambient_temp; /* the ambient_temp scalar, or NULL */
	tcs_handles components;   /* what was made of each type's entry */
	tcs_handles connections;  /* what was made of each connection */
} tcs_sim_yaml_world;

/* An entry of the editor's nodes: `- { node: zone, x: -94, y: 185 }`. */
typedef struct tcs_sim_yaml_placed {
	const char *node; /* the component */
	int32_t x;        /* across */
	int32_t y;        /* down */
} tcs_sim_yaml_placed;

/* An entry of the editor's pages: `thermostat-common: [zone]`. */
typedef struct tcs_sim_yaml_page {
	const char *subdiagram; /* the subdiagram whose page it is */
	tcs_texts components;   /* the components drawn on it */
} tcs_sim_yaml_page;

/* The tcs-cfge section. */
typedef struct tcs_sim_yaml_editor {
	tcs_handles nodes; /* what was made of each entry of nodes */
	tcs_handles pages; /* what was made of each entry of pages */
} tcs_sim_yaml_editor;

/* The file: a mapping of sections. Each void * is NULL where the file has
 * no such section, or the handler made NULL of it. */
typedef struct tcs_sim_yaml_file {
	const char *description; /* the description scalar, or NULL */
	void *tcspecial;         /* what was made of tcspecial */
	void *tcs_sim;           /* what was made of tcs-sim */
	void *gateway;           /* what was made of gateway */
	void *world;             /* what was made of world */
	tcs_handles groups;      /* what was made of each group */
	tcs_handles devices;     /* what was made of each type's entry */
	void *editor;            /* what was made of tcs-cfge */
} tcs_sim_yaml_file;

/* A YAML simulator file's handler: as a configuration's. */
typedef struct tcs_sim_yaml_handler {
	int (*settings)(void *context, const tcs_sim_yaml_settings *parts,
	                void **made);
	int (*group)(void *context, const tcs_sim_yaml_group *parts,
	             void **made);
	int (*device)(void *context, const tcs_sim_yaml_device *parts,
	              void **made);
	int (*device_type)(void *context, const tcs_sim_yaml_device_type *parts,
	                   void **made);
	int (*component)(void *context, const tcs_sim_yaml_component *parts,
	                 void **made);
	int (*component_type)(void *context,
	                      const tcs_sim_yaml_component_type *parts,
	                      void **made);
	int (*connection)(void *context, const tcs_sim_yaml_connection *parts,
	                  void **made);
	int (*world)(void *context, const tcs_sim_yaml_world *parts,
	             void **made);
	int (*placed)(void *context, const tcs_sim_yaml_placed *parts,
	              void **made);
	int (*page)(void *context, const tcs_sim_yaml_page *parts, void **made);
	int (*editor)(void *context, const tcs_sim_yaml_editor *parts,
	              void **made);
	int (*file)(void *context, const tcs_sim_yaml_file *parts, void **made);
	/* Frees a handle never handed on; NULL where there is nothing to
	 * free. */
	void (*drop)(void *context, void *made);
} tcs_sim_yaml_handler;

/** Reads a YAML simulator file's text through a handler.
 *
 * @param text     The file's text, NUL-terminated.
 * @param handler  The callbacks.
 * @param context  What each callback is given first.
 * @param file     Where the file callback's handle is written.
 * @return         0, or -1 where the text is not YAML, is not in a
 *                 simulator file's shape, or a callback refused it;
 *                 tcs_last_error() then says why, with the path of keys
 *                 and the line. */
int tcs_sim_yaml_parse(const char *text, const tcs_sim_yaml_handler *handler,
                       void *context, void **file);

/* -- A simulator file, in XML -- */

/* A section of settings: <tcspecial>, <tcs-sim> or <gateway>. */
typedef struct tcs_sim_xml_settings {
	int section;        /* TCS_SETTINGS_TCSPECIAL, _TCS_SIM or _GATEWAY */
	tcs_pairs settings; /* each element's name and its text, each once */
	tcs_position at;    /* where it starts */
} tcs_sim_xml_settings;

/* A <group name="zone_temps"> and its settings. */
typedef struct tcs_sim_xml_group {
	const char *name;   /* the name attribute */
	tcs_pairs settings; /* each element's name and its value */
	tcs_position at;    /* where it starts */
} tcs_sim_xml_group;

/* A <device name="temp_1"> and its settings, in a <type>. */
typedef struct tcs_sim_xml_device {
	const char *device_type; /* its type, from the <type> it is in */
	/* Its maker, "ti" or "unknown"; NULL for a type that is not
	 * hardware. */
	const char *manufacturer;
	/* Its part number, "ina226" or "unk-1"; NULL for a type that is
	 * not hardware. */
	const char *part;
	const char *name;   /* the name attribute */
	tcs_pairs settings; /* each element's name and its value */
	tcs_position at;    /* where it starts */
} tcs_sim_xml_device;

/* A <type name="network"> of <simulated_devices>. */
typedef struct tcs_sim_xml_device_type {
	const char *name;    /* the name attribute: the type */
	tcs_handles devices; /* what was made of each device */
	tcs_position at;     /* where it starts */
} tcs_sim_xml_device_type;

/* The <simulator> element. Each void * is NULL where the file has no such
 * section, or the handler made NULL of it. */
typedef struct tcs_sim_xml_file {
	const char *xml_schema_namespace; /* xmlns:xsi, or NULL */
	/* Xsi:noNamespaceSchemaLocation, or NULL. */
	const char *xml_schema_location;
	const char *description; /* the <description>'s text, or NULL */
	void *tcspecial;         /* what was made of <tcspecial> */
	void *tcs_sim;           /* what was made of <tcs-sim> */
	void *gateway;           /* what was made of <gateway> */
	tcs_handles groups;      /* what was made of each <group> */
	tcs_handles devices;     /* what was made of each <type> */
	tcs_position at;         /* where <simulator> starts */
} tcs_sim_xml_file;

/* An XML simulator file's handler. */
typedef struct tcs_sim_xml_handler {
	int (*settings)(void *context, const tcs_sim_xml_settings *parts,
	                void **made);
	int (*group)(void *context, const tcs_sim_xml_group *parts,
	             void **made);
	int (*device)(void *context, const tcs_sim_xml_device *parts,
	              void **made);
	int (*device_type)(void *context, const tcs_sim_xml_device_type *parts,
	                   void **made);
	int (*file)(void *context, const tcs_sim_xml_file *parts, void **made);
	/* Frees a handle never handed on; NULL where there is nothing to
	 * free. */
	void (*drop)(void *context, void *made);
} tcs_sim_xml_handler;

/** Reads an XML simulator file's text through a handler.
 *
 * @param text     The file's text, NUL-terminated.
 * @param handler  The callbacks.
 * @param context  What each callback is given first.
 * @param file     Where the file callback's handle is written.
 * @return         0, or -1 where the text is not XML, is not in a
 *                 simulator file's shape, or a callback refused it;
 *                 tcs_last_error() then says why, with the line and
 *                 column. */
int tcs_sim_xml_parse(const char *text, const tcs_sim_xml_handler *handler,
                      void *context, void **file);

/* ---- Beacons ------------------------------------------------------------ */

/* How long it has been since the vehicle's last beacon arrived, counted in
 * beacons missed in a row at the configuration's beacon.default_interval. */
typedef enum tcs_stage {
	TCS_STAGE_UNHEARD = 0, /* nothing has arrived, or nothing can be said */
	TCS_STAGE_HEARD = 1,   /* fewer than four missed: being heard from */
	TCS_STAGE_AGING = 2,   /* four to seven missed */
	/* Eight or more: waiting to be heard from again. */
	TCS_STAGE_WAITING = 3
} tcs_stage;

/** Names a stage as a person reads it.
 *
 * @param stage  The stage.
 * @return       "Unheard", "Heard", "Aging" or "Waiting", or "" for a
 *               number that is no stage; static, never freed. */
const char *tcs_stage_label(tcs_stage stage);

/* What one pass of the beacon watch found. */
typedef struct tcs_pass {
	tcs_stage stage;
	/* Whether an indicator showing the stage is lit now. */
	int lit;
	int in_contact;     /* whether the spacecraft is being heard from */
	int heard;          /* whether any beacon has arrived */
	int64_t at_seconds; /* when the last one arrived: seconds since 1970, */
	uint32_t at_nanos;  /* and nanoseconds; both 0 where none has */
	/* Whether the beacon this pass heard says tcspecial has started
	 * again: its number went back. */
	int restarted;
	/* Whether the last beacon's restart flag was set: set at every
	 * start of the vehicle and from a RESTART, until it takes a
	 * Connect carrying its configuration's checksum. */
	int restart_flag;
	/* Whether the last beacon's memory flag said the vehicle's memory
	 * is locked into RAM; 0 where it runs without the lock, and
	 * before any beacon. */
	int memory_locked;
	/* Whether the last beacon's status flag said to send
	 * QUERY_STATUS: see tcs_client_query_status(). */
	int ask_status;
} tcs_pass;

/* The ground's end of the beacon link: a socket where the configuration says
 * beacons arrive, taking them only from where it says they come from. */
typedef struct tcs_beacons tcs_beacons;

/** Listens where the configuration says beacons arrive. Each pass keeps the
 * configuration's match: see tcs_configuration_matched().
 *
 * @param configuration  The configuration, which must have a tcspecial
 *                       section.
 * @return               The beacon watch, or NULL where beacons cannot be
 *                       received. */
tcs_beacons *tcs_beacons_listen(const tcs_configuration *configuration);

/** Waits for a beacon, or for the moment the stage or the indicator would
 * change by itself, and says what is so now. Before any beacon has arrived
 * it waits for one, unless it is woken: see tcs_beacons_wake().
 *
 * @param beacons  The beacon watch.
 * @param pass     Where what the pass found is written.
 * @return         0, or -1 on an error. */
int tcs_beacons_pass(tcs_beacons *beacons, tcs_pass *pass);

/** Says what the last beacon said.
 *
 * @param beacons  The beacon watch.
 * @return         "tcspecial v0.1.0 sha256 ..." and ", FLIGHT" or ", TEST",
 *                 the beacon's flight check, with ", MEMORY NOT LOCKED"
 *                 after it while its memory flag says so, ", ASK STATUS"
 *                 while its status flag does, and ", RESTARTED, NOT YET
 *                 MATCHED" while the restart flag is set; "<none>" before
 *                 any beacon; NULL on an error. */
const char *tcs_beacons_said(const tcs_beacons *beacons);

/** Counts what the last pass had to say on a console, which is news:
 * beacons missed, a restart, a configuration that differs.
 *
 * @param beacons  The beacon watch.
 * @return         How many remarks, at most TCS_MAX_REMARKS; 0 on an
 *                 error. */
size_t tcs_beacons_remark_count(const tcs_beacons *beacons);

/** Gives one of the last pass's remarks.
 *
 * @param beacons  The beacon watch.
 * @param index    Which remark, from 0 to tcs_beacons_remark_count() - 1.
 * @return         The remark, or NULL past the end or on an error. */
const char *tcs_beacons_remark(const tcs_beacons *beacons, size_t index);

/** Counts what the last pass found wrong, to be said whether or not anybody
 * asked: a beacon from somewhere beacons do not come from.
 *
 * @param beacons  The beacon watch.
 * @return         How many warnings, at most TCS_MAX_REMARKS; 0 on an
 *                 error. */
size_t tcs_beacons_warning_count(const tcs_beacons *beacons);

/** Gives one of the last pass's warnings.
 *
 * @param beacons  The beacon watch.
 * @param index    Which warning, from 0 to tcs_beacons_warning_count() - 1.
 * @return         The warning, or NULL past the end or on an error. */
const char *tcs_beacons_warning(const tcs_beacons *beacons, size_t index);

/** Stops listening for beacons and frees the watch.
 *
 * @param beacons  The beacon watch, or NULL to do nothing. */
void tcs_beacons_close(tcs_beacons *beacons);

/* What ends a beacon watch's pass from another thread, so that a thread
 * waiting for a beacon that may never come can be stopped and joined. A
 * handle of its own, because the watch is used from one thread at a time. */
typedef struct tcs_beacons_waker tcs_beacons_waker;

/** Makes what wakes a beacon watch's pass, before its thread is started.
 *
 * @param beacons  The beacon watch, not in a pass on another thread.
 * @return         The waker, or NULL on an error. */
tcs_beacons_waker *tcs_beacons_waker_open(const tcs_beacons *beacons);

/** Ends the pass the watch is in, or its next one if it is in none: that
 * pass finds nothing. Any thread may call it while the watch is open.
 *
 * @param waker  The waker.
 * @return       0, or -1 on an error. */
int tcs_beacons_wake(const tcs_beacons_waker *waker);

/** Frees a waker, before or after the watch it wakes is closed.
 *
 * @param waker  The waker, or NULL to do nothing. */
void tcs_beacons_waker_close(tcs_beacons_waker *waker);

/* ---- The vehicle's data ------------------------------------------------- */

/* A gateway node, open on the ground: a port for each node drawn into it. */
typedef struct tcs_gateway tcs_gateway;

/* One datum, and the node that produced it. */
typedef struct tcs_datum {
	const char *source;  /* the node's name */
	const uint8_t *data; /* what it produced, exactly as sent */
	size_t length;
} tcs_datum;

/** Opens a gateway node on the ground, which reads data only while the station
 * is matched for listening: see tcs_configuration_matched().
 *
 * @param configuration  The configuration.
 * @param gateway        The gateway node's name.
 * @return               The gateway node, or NULL where it cannot be opened. */
tcs_gateway *tcs_gateway_open(const tcs_configuration *configuration,
                              const char *gateway);

/** Takes the next datum from any of the gateway node's sources.
 *
 * @param gateway  The gateway node.
 * @param wait_ms  How long to wait, in milliseconds, or for ever where it is
 *                 negative.
 * @param datum    Where the datum is written; its source and data are the
 *                 gateway node's, good until the next receive.
 * @return         1 for a datum, 0 for none in that time, -1 on an
 *                 error. */
int tcs_gateway_receive(tcs_gateway *gateway, int64_t wait_ms,
                        tcs_datum *datum);

/** Closes a gateway node.
 *
 * @param gateway  The gateway node, or NULL to do nothing. */
void tcs_gateway_close(tcs_gateway *gateway);

/* ---- A consolidator's datum --------------------------------------------- */

/* A consolidator's layout, from the configuration: what its datum, a
 * structure of its inputs, is taken apart by. Each member of a fixed width is
 * at a fixed offset, and each string or bytes is a count and its bytes after
 * them; tcs_consolidation_unpack() puts each back in its place. */
typedef struct tcs_consolidation tcs_consolidation;

/* One input of a consolidation, and its value. */
typedef struct tcs_member {
	const char *input;   /* the input's name, as its world-in lists it */
	const uint8_t *data; /* its value, as its source sends it on a link */
	size_t length;
} tcs_member;

/** Opens the layout of a consolidator.
 *
 * @param configuration  The configuration.
 * @param node           The consolidator's name.
 * @return               The consolidation, or NULL where there is no such
 *                       node, it is not a consolidator, or its layout does
 *                       not work out. */
tcs_consolidation *tcs_consolidation_open(
	const tcs_configuration *configuration, const char *node);

/** How many inputs a consolidation has.
 *
 * @param consolidation  The consolidation.
 * @return               The count, or 0 where it is NULL. */
size_t tcs_consolidation_inputs(const tcs_consolidation *consolidation);

/** The name of an input.
 *
 * @param consolidation  The consolidation.
 * @param at             The input's place in its world-in, from 0.
 * @return               The name, held by the consolidation, or NULL past
 *                       its last input. */
const char *tcs_consolidation_input(const tcs_consolidation *consolidation,
                                    size_t at);

/** The type of an input, as a configuration writes it.
 *
 * @param consolidation  The consolidation.
 * @param at             The input's place in its world-in, from 0.
 * @return               The type, such as "u16" or "string(8)", held by the
 *                       consolidation, or NULL past its last input. */
const char *tcs_consolidation_type(const tcs_consolidation *consolidation,
                                   size_t at);

/** Takes a consolidator's datum apart into each input's value, allocating
 * nothing.
 *
 * @param consolidation  The consolidation.
 * @param datum          The datum, as tcs_gateway_receive() gave it.
 * @param length         Its length.
 * @param members        Where each input's name and value are written, in
 *                       the order of its world-in; the values are the
 *                       consolidation's, good until the next unpack.
 * @param count          How many members holds: at least
 *                       tcs_consolidation_inputs().
 * @return               How many members were written, or -1 where the
 *                       datum is not one the layout can have made or
 *                       members is too short. */
int tcs_consolidation_unpack(tcs_consolidation *consolidation,
                             const uint8_t *datum, size_t length,
                             tcs_member *members, size_t count);

/** Writes a consolidator's datum as text, as snprintf() does: each member
 * input=value, as a consolidator's defaults writes a default -- a number, 1
 * or 0 for a boolean, a string in quotes, bytes in hexadecimal in square
 * brackets -- in the order of its world-in.
 *
 * @param consolidation  The consolidation.
 * @param datum          The datum, as tcs_gateway_receive() gave it.
 * @param length         Its length.
 * @param between        What goes between members: " " for a line, "\n"
 *                       for a member to a line.
 * @param out            Where the text is written, or NULL to ask only its
 *                       length.
 * @param size           How many bytes out holds, its NUL included.
 * @return               The text's length, without its NUL, which is all of
 *                       it where it is less than size; or -1 where the
 *                       datum is not one the layout can have made. */
int64_t tcs_consolidation_text(tcs_consolidation *consolidation,
                               const uint8_t *datum, size_t length,
                               const char *between, char *out, size_t size);

/** Closes a consolidation.
 *
 * @param consolidation  The consolidation, or NULL to do nothing. */
void tcs_consolidation_close(tcs_consolidation *consolidation);

/* A value is what a computation that makes one sends: four bytes of a signed
 * count of its unit's steps, most significant first -- micro-kelvin for a
 * temperature, micro-volts for a voltage, millimetres for a length. Only the
 * configuration says which nodes send values, and in what unit -- every four
 * bytes read as one, so a datum's width cannot -- and these are how a station
 * asks it and reads one. */

/** Says whether a node sends values, as the configuration says: a compute
 * node whose function is to_kelvin, vote or process.
 *
 * @param configuration  The configuration.
 * @param node           The node's name, as a datum's source gives it.
 * @param values         Where 1 is written when it sends values, 0 when
 *                       not.
 * @return               0, or -1 where there is no such node. */
int tcs_configuration_sends_values(const tcs_configuration *configuration,
                                   const char *node, int *values);

/** Reads a value as a temperature.
 *
 * @param data    The datum's bytes; may be NULL where length is 0.
 * @param length  How many bytes data holds, which for a value is 4.
 * @param kelvin  Where the temperature is written, in kelvin.
 * @return        0, or -1 where the datum is not a value's width. */
int tcs_value_kelvin(const uint8_t *data, size_t length, double *kelvin);

/** Says what unit a node's values are in, as the configuration says.
 *
 * @param configuration  The configuration.
 * @param node           The node's name, as a datum's source gives it.
 * @param symbol         Where the unit's symbol is written -- "K", "V",
 *                       "m/s" -- good for as long as the program runs, or
 *                       NULL where the node does not send values.
 * @return               0, or -1 where there is no such node. */
int tcs_configuration_value_unit(const tcs_configuration *configuration,
                                 const char *node, const char **symbol);

/** Reads a value as a number in its unit.
 *
 * @param symbol  The unit, as tcs_configuration_value_unit gives it.
 * @param data    The datum's bytes; may be NULL where length is 0.
 * @param length  How many bytes data holds, which for a value is 4.
 * @param value   Where the number is written, in that unit.
 * @return        0, or -1 where the unit is not one or the datum is not a
 *                value's width. */
int tcs_value_in(const char *symbol, const uint8_t *data, size_t length,
                 double *value);

/* A decision is what a thermostat -- a compute node whose function is
 * thermostat -- sends where its type-out is boolean: the one byte 1 to
 * assert, 0 to unassert. One whose type-out is a whole number, as the lines
 * it drives take, sends that number instead. As with values, only the
 * configuration says which nodes send decisions, and these two are how a
 * station asks it and reads one. */

/** Says whether a node sends decisions, as the configuration says: a
 * compute node whose function is thermostat and whose type-out is
 * boolean.
 *
 * @param configuration  The configuration.
 * @param node           The node's name, as a datum's source gives it.
 * @param decisions      Where 1 is written when it sends decisions, 0 when
 *                       not.
 * @return               0, or -1 where there is no such node. */
int tcs_configuration_sends_decisions(const tcs_configuration *configuration,
                                      const char *node, int *decisions);

/** Reads a decision as on or off.
 *
 * @param data    The datum's bytes; may be NULL where length is 0.
 * @param length  How many bytes data holds.
 * @param on      Where 1 is written for on, 0 for off.
 * @return        0, or -1 where the datum is not the one byte 1 or 0. */
int tcs_decision_on(const uint8_t *data, size_t length, int *on);

/* A whole number is what a node sends where it states a whole number's type
 * -- u8 to u64, i8 to i64: a sensor's reading, what a set of GPIO lines is,
 * a thermostat's decision sent as what a switch takes. As wide as its type,
 * most significant byte first, the signed ones in two's complement. */

/** Reads an unsigned whole number.
 *
 * @param data    The datum's bytes; may be NULL where length is 0.
 * @param length  How many bytes data holds.
 * @param width   How many bytes the number is: 1, 2, 4 or 8.
 * @param value   Where the number is written.
 * @return        0, or -1 where the datum is not width bytes. */
int tcs_unsigned_in(const uint8_t *data, size_t length, size_t width,
                    uint64_t *value);

/** Reads a signed whole number.
 *
 * @param data    The datum's bytes; may be NULL where length is 0.
 * @param length  How many bytes data holds.
 * @param width   How many bytes the number is: 1, 2, 4 or 8.
 * @param value   Where the number is written.
 * @return        0, or -1 where the datum is not width bytes. */
int tcs_signed_in(const uint8_t *data, size_t length, size_t width,
                  int64_t *value);

/* A float is what a node sends where it states f32 or f64: a slider's
 * setting, say. IEEE 754, 4 or 8 bytes, most significant byte first. */

/** Reads a float.
 *
 * @param data    The datum's bytes; may be NULL where length is 0.
 * @param length  How many bytes data holds.
 * @param width   How many bytes the float is: 4 for an f32, 8 for an f64.
 * @param value   Where the float is written, an f32 widened, which is
 *                exact.
 * @return        0, or -1 where the datum is not width bytes, or width is
 *                neither 4 nor 8. */
int tcs_float_in(const uint8_t *data, size_t length, size_t width,
                 double *value);

/* Text is what a node sends where it states a string: UTF-8, at most the
 * bytes its string(<most>) says. */

/** Reads text into a buffer, ended with a nought. Where the buffer is too
 * small, as much as fits is copied, cut where a character starts, so that
 * what is copied is still UTF-8, and *cut says so.
 *
 * @param data        The datum's bytes; may be NULL where length is 0.
 * @param length      How many bytes data holds.
 * @param most        The most its type states, or SIZE_MAX for a string
 *                    that states none.
 * @param text        Where the text is written.
 * @param text_bytes  How many bytes text holds, the nought among them.
 * @param cut         Where 1 is written where the text was cut, 0 where
 *                    not.
 * @return            0, or -1 where the datum is not UTF-8, is longer than
 *                    most, or text holds no byte. */
int tcs_string_in(const uint8_t *data, size_t length, size_t most,
                  char *text, size_t text_bytes, int *cut);

/* ---- Data up to the vehicle --------------------------------------------- */

/* The way up to a gateway node: the address and port it binds aboard, from
 * which what is sent leaves by its moc-out links for the nodes they
 * reach. What goes up drives those nodes, as a command does, so it goes only
 * while the station is matched for commanding: see
 * tcs_configuration_matched(). */
typedef struct tcs_uplink tcs_uplink;

/** Opens the way up to a gateway node.
 *
 * @param configuration  The configuration.
 * @param gateway        The gateway node's name.
 * @return               The uplink, or NULL where there is no such gateway
 *                       node, it binds no address and port aboard, or no
 *                       socket can be made to send from. */
tcs_uplink *tcs_uplink_open(const tcs_configuration *configuration,
                            const char *gateway);

/** Sends one datum up, in one datagram, exactly as given. Until the station
 * is matched for commanding nothing goes, and it fails saying the
 * configurations are not yet matched.
 *
 * @param uplink  The uplink.
 * @param data    The datum's bytes; may be NULL where length is 0.
 * @param length  How many bytes data holds.
 * @return        0 once it has gone, or -1 on an error. */
int tcs_uplink_send(tcs_uplink *uplink, const uint8_t *data, size_t length);

/** Closes an uplink.
 *
 * @param uplink  The uplink, or NULL to do nothing. */
void tcs_uplink_close(tcs_uplink *uplink);

/* ---- Commands ----------------------------------------------------------- */

/* What the vehicle answered a command with. */
typedef enum tcs_status {
	TCS_STATUS_SUCCESS = 0,
	TCS_STATUS_FAILURE = 1,
	TCS_STATUS_INVALID_COMMAND = 2,
	TCS_STATUS_INVALID_PARAMETER = 3,
	TCS_STATUS_NOT_ARMED = 4,
	TCS_STATUS_NOT_FOUND = 5,
	TCS_STATUS_ALREADY_EXISTS = 6,
	TCS_STATUS_TIMEOUT = 7,
	/* 8 is not used: it was a command sent for another generation, when a
	 * command carried one. */
	/* Older than a command the vehicle has already taken since it last
	 * started, and not acted on: overtaken on the link by a later one, or
	 * sent by a client whose count has gone back. The client starts its
	 * count again past the newest the vehicle has taken at its next
	 * Connect. */
	TCS_STATUS_STALE = 9,
	/* Not acted on, because the vehicle has not been matched since it last
	 * started, or has taken a RESTART: it acts on nothing but CONNECT,
	 * RESTART_ARM and RESTART until a Connect carrying its configuration's
	 * checksum. Connect with the configuration whose checksum its beacons
	 * carry. */
	TCS_STATUS_UNMATCHED = 10
} tcs_status;

/* A status this library does not know is carried as the number the vehicle
 * sent: the numbers above keep their meanings for ever, and a vehicle of a
 * later build may add one. Anything but TCS_STATUS_SUCCESS is a refusal, and
 * one tcs_status_name() cannot name is said by its number. */

/** Names a status.
 *
 * @param status  The status.
 * @return        "Success", "NotFound" and so on, or "" for a number that
 *                is no status this library knows; static, never freed. */
const char *tcs_status_name(tcs_status status);

/* The ground's end of the two command links the configuration states. */
typedef struct tcs_client tcs_client;

/** Opens the two command links the configuration states. The client sends
 * nothing but CONNECT, RESTART_ARM and RESTART until the station is matched
 * for commanding: see tcs_configuration_matched().
 *
 * @param configuration  The configuration, which must have a tcspecial
 *                       section.
 * @return               The client, or NULL where the links cannot be
 *                       opened. */
tcs_client *tcs_client_open(const tcs_configuration *configuration);

/** Sends CONNECT: says what this end read, and hears what the vehicle read.
 *
 * It carries this configuration's checksum, and nothing else. Where that is
 * the vehicle's own, the vehicle clears the restart flag in its beacons and
 * opens its downlink and its other commands; where it is not, the vehicle
 * answers with its own checksum and changes nothing else. Answered with this
 * configuration's checksum, it makes the station matched for commanding once
 * it is matched for listening: see tcs_configuration_matched(). A start of
 * tcspecial sets the restart flag in its beacons, which ends the match, so
 * after one nothing but CONNECT, RESTART_ARM and RESTART goes until a
 * Connect is answered again. A vehicle that has taken a RESTART refuses
 * every CONNECT until it has gone, which is an error here: it matches
 * nothing, and agrees is not written. Connect again once the beacons of the
 * start that comes back arrive.
 *
 * @param client  The client.
 * @param agrees  Where 1 is written when the vehicle is flying this
 *                configuration -- the digests match -- and 0 when it is
 *                not, in which case no node command should be sent.
 * @return        0, or -1 on an error, a refused CONNECT among them. */
int tcs_client_connect(tcs_client *client, int *agrees);

/** Sends PING, to ask whether the vehicle's command link answers. Not sent
 * until the station is matched for commanding.
 *
 * @param client  The client.
 * @return        0 when it answered, or -1 on an error. */
int tcs_client_ping(tcs_client *client);

/** Sends START_NODE, to start a node.
 *
 * @param client  The client.
 * @param node    The node's id, from tcs_configuration_node_id().
 * @param status  Where what the vehicle answered is written.
 * @return        0, or -1 on an error. */
int tcs_client_start_node(tcs_client *client, uint32_t node,
                          tcs_status *status);

/** Sends STOP_NODE, to stop a node.
 *
 * @param client  The client.
 * @param node    The node's id, from tcs_configuration_node_id().
 * @param status  Where what the vehicle answered is written.
 * @return        0, or -1 on an error. */
int tcs_client_stop_node(tcs_client *client, uint32_t node, tcs_status *status);

/** Sends QUERY_NODE, to ask what a node is doing.
 *
 * @param client   The client.
 * @param node     The node's id, from tcs_configuration_node_id().
 * @param status   Where what the vehicle answered is written.
 * @param enabled  Where 1 is written when the node is running, 0 when not.
 * @param thread   Where a tcs_error_number for the node's thread is
 *                 written: TCS_NO_THREAD where it could not be started,
 *                 which is why a node nobody stopped is stopped.
 * @return         0, or -1 on an error. */
int tcs_client_query_node(tcs_client *client, uint32_t node, tcs_status *status,
                          int *enabled, int *thread);

/** Sends RESTART_ARM, to arm a restart onto a configuration the vehicle
 * holds. One it does not hold is answered TCS_STATUS_NOT_FOUND, and nothing
 * is armed.
 *
 * @param client  The client.
 * @param key     The key, which the RESTART that follows must carry.
 * @param target  The checksum of the configuration to restart onto, as 64
 *                lower-case hex digits, as tcs-verify prints it; or NULL for
 *                this configuration's, which is a plain restart.
 * @param status  Where what the vehicle answered is written.
 * @return        0, or -1 on an error. */
int tcs_client_restart_arm(tcs_client *client, uint64_t key, const char *target,
                           tcs_status *status);

/** Sends RESTART, to restart the vehicle onto the configuration the last
 * RESTART_ARM named, which must have armed it with the same key and the
 * same target: the beacons carry the restart flag from then, the process
 * restarts, and its beacons start again at #1, carrying the target's
 * checksum, the flag still set until a Connect carrying it. A target the
 * vehicle no longer holds, or cannot load, is answered TCS_STATUS_NOT_FOUND,
 * and nothing restarts.
 *
 * Look at the beacons before sending it again for want of an answer: they
 * say whether it was taken, and the answer may never arrive. Nothing is held
 * back on this client after it: the vehicle that takes it answers every
 * command but CONNECT, RESTART_ARM and RESTART TCS_STATUS_UNMATCHED until it
 * has gone, and the start that comes back does the same until a CONNECT
 * carries its checksum. Its beacons carry the restart flag, which ends the
 * station's match, so the client refuses the rest, unsent, from then until
 * it is matched again.
 *
 * @param client  The client.
 * @param key     The key the last RESTART_ARM armed the restart with.
 * @param target  The checksum the last RESTART_ARM carried, as 64
 *                lower-case hex digits, or NULL for this configuration's.
 * @param status  Where what the vehicle answered is written.
 * @return        0, or -1 on an error. */
int tcs_client_restart(tcs_client *client, uint64_t key, const char *target,
                       tcs_status *status);

/* The longest attribute name, and the longest value, a SET_NODE carries, in
 * bytes. Longer is refused here, and not sent. */
#define TCS_ATTRIBUTE_BYTES 64
#define TCS_VALUE_BYTES 256

/** Writes a setting's value as SET_NODE carries it: a datum of the type
 * the configuration sets the attribute as, in that type's own encoding,
 * read from text as an operator types it. A thermostat's setpoint, "293.15",
 * is four bytes of micro-kelvin.
 *
 * @param configuration  The configuration.
 * @param node           The node's name.
 * @param attribute      The attribute's name.
 * @param text           The value, as text.
 * @param value          Where the value is written: room for
 *                       TCS_VALUE_BYTES.
 * @param length         Where how many bytes it is is written.
 * @return               0, or -1 where the node takes no such setting or
 *                       the text is not a value of its type. */
int tcs_configuration_setting(const tcs_configuration *configuration,
                              const char *node, const char *attribute,
                              const char *text, uint8_t *value, size_t *length);

/** Sends SET_NODE, to set an attribute of a node, which the configuration
 * must let the ground set. Where the vehicle refuses, tcs_client_reason()
 * says why.
 *
 * @param client     The client.
 * @param node       The node's id, from tcs_configuration_node_id().
 * @param attribute  The attribute's name, of at most TCS_ATTRIBUTE_BYTES.
 * @param value      The value's bytes, a datum of the attribute's type as
 *                   tcs_configuration_setting() writes it; may be NULL
 *                   where length is 0.
 * @param length     How many bytes value holds, at most TCS_VALUE_BYTES.
 * @param status     Where what the vehicle answered is written.
 * @return           0, or -1 on an error. */
int tcs_client_set_node(tcs_client *client, uint32_t node,
                        const char *attribute, const uint8_t *value,
                        size_t length, tcs_status *status);

/** Says why the vehicle refused the last SET_NODE this client sent.
 *
 * @param client  The client.
 * @return        Which attribute no binding names, and its spelling where
 *                that was what was wrong, or what the node would not take;
 *                "" where it did not refuse; NULL on an error. The client's,
 *                good until its next SET_NODE; at most TCS_TEXT_BYTES, its
 *                NUL included. */
const char *tcs_client_reason(const tcs_client *client);

/* How many bytes of a transfer a sample holds: the head of it. */
#define TCS_SAMPLE_BYTES 8

/* The last datum a node moved one way. */
typedef struct tcs_sample {
	int moved; /* whether one has moved at all */
	/* When, in microseconds since 1970; 0 where none has. */
	int64_t at_micros;
	uint32_t total; /* bytes in the whole transfer, */
	uint8_t length; /* of which bytes holds the first length */
	uint8_t bytes[TCS_SAMPLE_BYTES];
} tcs_sample;

/** Sends QUERY_NODE_SAMPLE, to ask for the last datum a node took and the
 * last it gave.
 *
 * @param client  The client.
 * @param node    The node's id, from tcs_configuration_node_id().
 * @param status  Where what the vehicle answered is written.
 * @param taken   Where the last datum the node took is written.
 * @param given   Where the last datum the node gave is written.
 * @return        0, or -1 on an error. */
int tcs_client_query_node_sample(tcs_client *client, uint32_t node,
                                 tcs_status *status, tcs_sample *taken,
                                 tcs_sample *given);

/* How many threads one answer to QUERY_THREADS tells of. */
#define TCS_THREADS_PER_ANSWER 32

/* The node a thread that belongs to no node is given. */
#define TCS_NO_NODE 0xFFFFFFFFu

/* What one of tcspecial's threads is for. A vehicle of a later build may
 * give a role this library does not know, by its number. */
typedef enum tcs_thread_role {
	TCS_THREAD_MAIN = 0,     /* starts the vehicle and waits */
	TCS_THREAD_SIGNALS = 1,  /* takes SIGINT and SIGTERM */
	TCS_THREAD_COMMANDS = 2, /* takes and answers commands */
	TCS_THREAD_BEACONS = 3,  /* sends the beacons */
	TCS_THREAD_SEGSEND = 4,  /* hands logs' segments to segsend */
	TCS_THREAD_NODE = 5,     /* a node's: node names it */
	/* A device's link to the ground: node names the device. */
	TCS_THREAD_GROUND_LINK = 6
} tcs_thread_role;

/* One of tcspecial's threads, and how deep it has been into its stack. */
typedef struct tcs_thread {
	int role;       /* a tcs_thread_role, or a later build's number */
	uint32_t node;  /* the node it belongs to, or TCS_NO_NODE */
	uint32_t stack; /* the bytes of stack it was given */
	/* The most of them it has used since it started: a little more
	 * than it used, never less. */
	uint32_t deepest;
	/* The bytes of heap its node made as it was built and still
	 * holds; 0 for a thread of no node. */
	uint32_t built;
} tcs_thread;

/* What lock_limit is where there is no limit. */
#define TCS_UNLIMITED UINT64_MAX

/* The memory the whole of tcspecial has, in bytes. */
typedef struct tcs_memory {
	/* Everything mapped, touched or not: what a lock of everything is
	 * held to the limit by. */
	uint64_t mapped;
	uint64_t resident; /* what is in RAM */
	uint64_t locked;   /* what is locked into RAM */
	/* The limit on what it may lock, or TCS_UNLIMITED. */
	uint64_t lock_limit;
	uint64_t code; /* mapped of the program's own file */
	/* Mapped of every other file: the C library, the loader and any
	 * other library. */
	uint64_t libraries;
	/* The first thread's stack; every other thread's is its
	 * tcs_thread's stack. */
	uint64_t main_stack;
	/* What the allocator has handed out and not had back. */
	uint64_t heap_in_use;
	uint64_t heap_free;    /* what the allocator holds free in its heap */
	uint64_t large_blocks; /* blocks the allocator mapped on their own */
} tcs_memory;

/** Names a thread's role.
 *
 * @param role  The role.
 * @return      "main", "node", "ground link" and so on, or "" for a number
 *              that is no role this library knows; static, never freed. */
const char *tcs_thread_role_name(int role);

/** Sends QUERY_THREADS, to ask how much memory tcspecial has, and what its
 * threads are for and how deep each has been into its stack, from the thread
 * at position first, in the order they started. One answer tells of up to
 * TCS_THREADS_PER_ANSWER; ask again from first plus told until first
 * reaches total for the rest. Asking changes nothing aboard.
 *
 * @param client   The client.
 * @param first    The position of the first thread to tell of.
 * @param status   Where what the vehicle answered is written.
 * @param memory   Where the memory the whole process has is written.
 * @param total    Where how many threads the vehicle has is written.
 * @param threads  Where the threads are written: room for
 *                 TCS_THREADS_PER_ANSWER.
 * @param told     Where how many of threads were written is written.
 * @return         0, or -1 on an error. */
int tcs_client_query_threads(tcs_client *client, uint32_t first,
                             tcs_status *status, tcs_memory *memory,
                             uint32_t *total, tcs_thread *threads,
                             size_t *told);

/* An error number: what the vehicle found of one thing QUERY_STATUS
 * answers for, as tcsprotocol::status::ErrorNumber numbers it. A vehicle
 * of a later build may give a number this library does not know. */
typedef enum tcs_error_number {
	TCS_NO_ERROR = 0,       /* nothing is wrong with it */
	TCS_NOT_FOUND = 1,      /* the program is not there */
	TCS_NOT_EXECUTABLE = 2, /* it is there, and may not be run */
	/* It is there and runnable, and could not be started. */
	TCS_NOT_STARTED = 3,
	TCS_STOPPED = 4, /* what runs it has stopped */
	/* Its thread could not be started, and the vehicle runs without
	 * it. */
	TCS_NO_THREAD = 5
} tcs_error_number;

/* The vehicle's status: of each thing it answers for, an error number. */
typedef struct tcs_vehicle_status {
	/* A tcs_error_number: segsend, the program each filled telemetry
	 * log segment is handed to. */
	int segsend;
	/* A tcs_error_number: the thread that takes SIGINT and SIGTERM;
	 * TCS_NO_THREAD where it could not be started, when either ends
	 * tcspecial at once rather than stopping it in order. */
	int signals;
	/* A tcs_error_number: the nodes' threads; TCS_NO_THREAD while any
	 * node's could not be started. Each such node is left disabled, and
	 * enabling it tries again. */
	int nodes;
} tcs_vehicle_status;

/** Names an error number, as link.xtce labels it.
 *
 * @param number  The error number.
 * @return        "NoError", "NotFound" and so on, or "" for a number this
 *                library does not know; static, never freed. */
const char *tcs_error_number_name(int number);

/** Says what an error number means, in an operator's words.
 *
 * @param number  The error number.
 * @return        "the program is not there" and so on, or "" for a number
 *                this library does not know; static, never freed. */
const char *tcs_error_number_meaning(int number);

/** Sends QUERY_VERSION, a fixed command, to ask the vehicle's build version.
 * Sent whether or not the station is matched: it is how a station learns
 * what a vehicle is before the two agree about anything else.
 *
 * @param client  The client.
 * @param status  Where what the vehicle answered is written.
 * @param major   Where the major version is written.
 * @param minor   Where the minor version is written.
 * @param patch   Where the patch version is written.
 * @return        0, or -1 on an error. */
int tcs_client_query_version(tcs_client *client, tcs_status *status,
                             int *major, int *minor, int *patch);

/** Sends QUERY_STATUS_VERSION, a fixed command, to ask the layout of the
 * vehicle's QUERY_STATUS answer, by number. Sent whether or not the station
 * is matched. tcs_client_query_status() asks it first itself, and refuses a
 * layout this library cannot read.
 *
 * @param client          The client.
 * @param status          Where what the vehicle answered is written.
 * @param status_version  Where the number is written.
 * @return                0, or -1 on an error. */
int tcs_client_query_status_version(tcs_client *client, tcs_status *status,
                                    int *status_version);

/** Sends QUERY_STATUS, to ask what is wrong with what the vehicle runs
 * beside its nodes. Asked when a beacon's status flag says to (the
 * ask_status of a tcs_pass), and at any time; asking changes nothing
 * aboard. The answer's layout is the vehicle's status version's, which is
 * asked first, with QUERY_STATUS_VERSION: one this library cannot read --
 * a vehicle built after it -- is an error, and QUERY_STATUS is not sent.
 *
 * @param client   The client.
 * @param status   Where what the vehicle answered is written.
 * @param vehicle  Where the vehicle's status is written.
 * @return         0, or -1 on an error. */
int tcs_client_query_status(tcs_client *client, tcs_status *status,
                            tcs_vehicle_status *vehicle);

/* How many inputs one answer to QUERY_CONSOLIDATOR tells of. */
#define TCS_INPUTS_PER_ANSWER 32

/* What a consolidator has sent since the vehicle started. A datum sent in a
 * pass in which two triggers fired is one datum, counted once in sent and
 * once under each trigger, so the three may add up to more than sent. */
typedef struct tcs_consolidator_counts {
	uint64_t sent;          /* the datums it has sent */
	uint64_t sent_all_new;  /* those sent with every input new */
	uint64_t sent_interval; /* those sent as its interval came round */
	uint64_t sent_moc;      /* those sent for what came to its moc-in */
	/* Readings refused for not being of their input's type. */
	uint64_t refused;
} tcs_consolidator_counts;

/* How often one input of a consolidator went into a datum held or as its
 * default; how often it went in new is sent less the two. */
typedef struct tcs_input_counts {
	uint64_t held; /* the datums it went into held: the reading before */
	/* Those it went into as its default: nothing had arrived. */
	uint64_t none;
} tcs_input_counts;

/** Sends QUERY_CONSOLIDATOR, to ask what a consolidator has sent, by
 * trigger, and how often each of its inputs, from the one at position first
 * in its world-in, went into a datum held or as its default. One answer
 * tells of up to TCS_INPUTS_PER_ANSWER; ask again from first plus told
 * until first reaches total for the rest. A node that is not a
 * consolidator is answered TCS_STATUS_INVALID_PARAMETER. Asking changes
 * nothing aboard.
 *
 * @param client  The client.
 * @param node    The consolidator's node id.
 * @param first   The position of the first input to tell of.
 * @param status  Where what the vehicle answered is written.
 * @param counts  Where what it has sent is written.
 * @param total   Where how many inputs it has is written.
 * @param inputs  Where the inputs' counts are written: room for
 *                TCS_INPUTS_PER_ANSWER.
 * @param told    Where how many of inputs were written is written.
 * @return        0, or -1 on an error. */
int tcs_client_query_consolidator(tcs_client *client, uint32_t node,
                                  uint32_t first, tcs_status *status,
                                  tcs_consolidator_counts *counts,
                                  uint32_t *total, tcs_input_counts *inputs,
                                  size_t *told);

/** Closes the command links and frees the client.
 *
 * @param client  The client, or NULL to do nothing. */
void tcs_client_close(tcs_client *client);

/* ---- Pinging a ping node ------------------------------------------------ */

/* A ping goes up to a gateway node, which hands it to the vehicle's ping node;
 * the answer, with the vehicle's time on the end, comes down as that ping
 * node's data from the same gateway node, which a station takes with
 * tcs_gateway_receive and hands back here. */
typedef struct tcs_pinger tcs_pinger;

/* What there is to know of the pings, at one moment. Times are nanoseconds
 * since 1970; the three lengths of time are nanoseconds, and the two one-way
 * ones are each read across the ground's clock and the vehicle's, so either
 * may be negative -- their sum is the round trip. */
typedef struct tcs_exchange {
	int sent;        /* whether a ping has been sent */
	int64_t sent_at; /* when the last went, by the ground's clock */
	/* Whether the last ping's own answer has arrived. */
	int answered;
	int64_t received_at; /* when it arrived, by the ground's clock */
	int64_t answered_at; /* when the vehicle had the ping, by its clock */
	int64_t round_trip;  /* ground sent to ground received */
	int64_t up;          /* ground sent to vehicle had */
	int64_t down;        /* vehicle had to ground received */
} tcs_exchange;

/** Opens a way to ping the ping node the configuration lets the ground
 * reach both ways whose name sorts first, through its gateway node.
 *
 * @param configuration  The configuration.
 * @return               The pinger, or NULL where there is no such ping
 *                       node or its gateway node cannot be reached. */
tcs_pinger *tcs_pinger_open(const tcs_configuration *configuration);

/** Names the ping node, which a datum from tcs_gateway_receive() is an answer
 * from.
 *
 * @param pinger  The pinger.
 * @return        The ping node's name, or NULL on an error. */
const char *tcs_pinger_node(const tcs_pinger *pinger);

/** Names the gateway node the ping node's answers are to be received from.
 *
 * @param pinger  The pinger.
 * @return        The gateway node's name, or NULL on an error. */
const char *tcs_pinger_gateway(const tcs_pinger *pinger);

/** Sends the next ping, numbered from one.
 *
 * @param pinger  The pinger.
 * @return        0, or -1 on an error. */
int tcs_pinger_ping(tcs_pinger *pinger);

/** Folds in a datum the ping node sent down, which has just arrived.
 *
 * @param pinger  The pinger.
 * @param data    The datum's bytes; may be NULL where length is 0.
 * @param length  How many bytes data holds.
 * @return        0, or -1 on an error. */
int tcs_pinger_answered(tcs_pinger *pinger, const uint8_t *data, size_t length);

/** Says what there is to know of the pings now.
 *
 * @param pinger    The pinger.
 * @param exchange  Where it is written.
 * @return          0, or -1 on an error. */
int tcs_pinger_exchange(const tcs_pinger *pinger, tcs_exchange *exchange);

/** Gives the last ping sent, as text.
 *
 * @param pinger  The pinger.
 * @return        The ping, "<none>" before one is sent, or NULL on an
 *                error. */
const char *tcs_pinger_sent(const tcs_pinger *pinger);

/** Gives the last thing received from the ping node, as text.
 *
 * @param pinger  The pinger.
 * @return        What was received, "<none>" before anything has been, or
 *                NULL on an error. */
const char *tcs_pinger_received(const tcs_pinger *pinger);

/** Frees a pinger.
 *
 * @param pinger  The pinger, or NULL to do nothing. */
void tcs_pinger_close(tcs_pinger *pinger);

#ifdef __cplusplus
}
#endif

/* ---- C++ ---------------------------------------------------------------- */

#if defined(__cplusplus) && __cplusplus >= 201703L

/*
 * What only C++ can use, from C++17 on; older C++ has the C above. A
 * configuration read into a tree of C++ values, tcs::config::read, and
 * read through a handler whose methods make values of their own types,
 * tcs::config::parse. Both are written over the C above, and need nothing
 * linked but this library.
 *
 * Unlike the C callbacks, the handler is the same for either language --
 * its parts give XML's positions where there are some -- and what each of
 * its methods makes is a value of the type it returns, handed to the method
 * of the thing that holds it as that type: no void * to cast and no drop to
 * write. A method refuses the file by throwing; the parse then throws what
 * it threw. A file the reader refuses is thrown as tcs::config::Refused,
 * saying why and where.
 *
 * Reading allocates, as the C does: it is for a station starting, never for
 * its loop. Each call keeps nothing between calls, so several threads may
 * read files at once, each with its own handler.
 */

#include <cstdint>
#include <exception>
#include <optional>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace tcs {
namespace config {

/* Which language a configuration's text is in. */
enum class Format {
	Yaml = TCS_CONFIG_YAML, /* YAML, a .ytcs file */
	Xml = TCS_CONFIG_XML    /* XML, a .xtcs file */
};

/* Which section a node or a type is in. */
enum class Section {
	Gateways = TCS_SECTION_GATEWAYS, /* gateways */
	Vehicle = TCS_SECTION_VEHICLE,   /* vehicle */
	Devices = TCS_SECTION_DEVICES    /* devices */
};

/* A file the reader refused: what() says why, and where in the file. */
class Refused : public std::runtime_error {
public:
	using std::runtime_error::runtime_error;
};

/* A name and the value written beside it. */
using Pair = std::pair<std::string, std::string>;

/* An attribute written as a list, and its values in order. */
using Listed = std::pair<std::string, std::vector<std::string>>;

/* Where an element starts in an XML file. */
struct Position {
	std::size_t line;   /* the line, counted from one */
	std::size_t column; /* the column of its <, counted from one */
};

/* An include. */
struct Include {
	std::string subdiagram; /* the subdiagram's name */
	std::string path;       /* the file, without its extension */
};

/* The exports: the names under each terminal. */
struct Exports {
	std::vector<std::string> world_in;  /* under world-in */
	std::vector<std::string> world_out; /* under world-out */
	std::vector<std::string> moc_in;    /* under moc-in */
	std::vector<std::string> moc_out;   /* under moc-out */
};

/* An entry of the tcspecial section: a value, or values under names. */
struct Setting {
	std::string key;                  /* its name */
	std::optional<std::string> value; /* its value, for a value */
	/* Its names and values, for a mapping. */
	std::vector<Pair> mapping;
};

/* A device group. */
struct Group {
	std::string name;     /* its name */
	std::string polling_interval; /* as written */
};

/* A node. */
struct Node {
	Section section;       /* its section */
	std::string node_type; /* its type */
	/* Its maker, for a device that is hardware. */
	std::optional<std::string> manufacturer;
	std::optional<std::string> part;      /* its part number, likewise */
	std::optional<std::string> datasheet; /* its part's datasheet */
	std::string name;                     /* its name */
	std::optional<std::string> group;     /* its group */
	/* Its attributes, in the order written. */
	std::vector<Pair> attributes;
	/* Each attribute written as a list. */
	std::vector<Listed> listed;
	std::vector<std::string> world_out; /* its world-out links */
	std::vector<std::string> moc_out;   /* its moc-out links */
	std::vector<std::string> world_in;  /* its world-in names */
	std::vector<std::string> moc_in;    /* its moc-in names */
};

/* A type of a node section, and its nodes. */
struct Typed {
	Section section;         /* its section */
	std::string node_type;   /* the type */
	std::vector<Node> nodes; /* its nodes, in the order written */
};

/* A command binding. */
struct Command {
	std::string from; /* the gateway node the command arrives on */
	std::string sets; /* what it sets: node.attribute */
};

/* Where the editor drew a node. */
struct Placed {
	std::string node; /* the node */
	std::int32_t x;   /* across */
	std::int32_t y;   /* down */
};

/* A concern the editor set aside for a node. */
struct Aside {
	std::string node;    /* the node */
	std::string concern; /* the concern */
};

/* The editor's tcs-cfge section. */
struct Editor {
	std::vector<Placed> nodes;    /* where each node was drawn */
	std::vector<Aside> set_aside; /* the concerns set aside */
};

/* A whole configuration file: what it says, the same from either
 * language. */
struct File {
	std::optional<std::string> xml_schema_namespace; /* XML's xmlns:xsi */
	std::optional<std::string> xml_schema_location;  /* XML's schema */
	std::optional<std::string> description;          /* the description */
	std::vector<Include> include;                    /* the includes */
	std::optional<Exports> exports;                  /* the exports */
	/* Its entries, where it has the section. */
	std::optional<std::vector<Setting>> tcspecial;
	std::vector<Group> device_groups; /* the device groups */
	std::vector<Typed> gateways;      /* gateways' types */
	std::vector<Typed> vehicle;       /* vehicle's types */
	std::vector<Typed> devices;       /* devices' types */
	std::vector<Command> commands;    /* the bindings */
	std::optional<Editor> editor;     /* the editor's */
};

/* What a handler is given for a type: the type, and what its node method
 * made of each node. */
template <class N>
struct TypedParts {
	Section section;            /* its section */
	std::string node_type;      /* the type */
	std::vector<N> nodes;       /* what was made of each node */
	std::optional<Position> at; /* where it starts, in XML */
};

/* What a handler is given for the editor's section. */
template <class P, class A>
struct EditorParts {
	std::vector<P> nodes;       /* what was made of each placing */
	std::vector<A> set_aside;   /* what was made of each concern */
	std::optional<Position> at; /* where it starts, in XML */
};

/* What a handler is given for the whole file: what each of its methods made
 * of each part. */
template <class I, class E, class S, class G, class T, class C, class Ed>
struct FileParts {
	std::optional<std::string> xml_schema_namespace; /* XML's xmlns:xsi */
	std::optional<std::string> xml_schema_location;  /* XML's schema */
	std::optional<std::string> description;          /* the description */
	std::vector<I> include;                  /* made of each include */
	std::optional<E> exports;                /* made of the exports */
	std::optional<std::vector<S>> tcspecial; /* made of each entry */
	std::vector<G> device_groups;            /* made of each group */
	std::vector<T> gateways;                 /* made of gateways' types */
	std::vector<T> vehicle;                  /* made of vehicle's types */
	std::vector<T> devices;                  /* made of devices' types */
	std::vector<C> commands;                 /* made of each binding */
	std::optional<Ed> editor;                /* made of the editor's */
	std::optional<Position> at;              /* where it starts, in XML */
};

namespace detail {

/** Copies a string the library gave, which may be NULL.
 *
 * @param s  The string, or NULL.
 * @return   It, or nothing for NULL. */
inline std::optional<std::string> maybe(const char *s)
{
	if (s == nullptr)
		return std::nullopt;
	return std::string(s);
}

/** Copies an array of strings the library gave.
 *
 * @param texts  The strings.
 * @return       Them. */
inline std::vector<std::string> texts(const tcs_texts &texts)
{
	return std::vector<std::string>(texts.items, texts.items + texts.count);
}

/** Copies names and values the library gave.
 *
 * @param pairs  The names and values.
 * @return       Them. */
inline std::vector<Pair> pairs(const tcs_pairs &pairs)
{
	std::vector<Pair> out;
	for (std::size_t i = 0; i < pairs.count; i++)
		out.emplace_back(pairs.items[i].key, pairs.items[i].value);
	return out;
}

/** Copies listed attributes the library gave.
 *
 * @param listed  The attributes.
 * @return        Them. */
inline std::vector<Listed> listeds(const tcs_listeds &listed)
{
	std::vector<Listed> out;
	for (std::size_t i = 0; i < listed.count; i++)
		out.emplace_back(listed.items[i].key,
		                 texts(listed.items[i].values));
	return out;
}

/** Copies a node, from the tree or from a callback's parts: the two have
 * the same members.
 *
 * @param n  The node.
 * @return   It. */
template <class CNode>
Node node(const CNode &n)
{
	return Node{static_cast<Section>(n.section),
	            n.node_type,
	            maybe(n.manufacturer),
	            maybe(n.part),
	            maybe(n.datasheet),
	            n.name,
	            maybe(n.group),
	            pairs(n.attributes),
	            listeds(n.listed),
	            texts(n.world_out),
	            texts(n.moc_out),
	            texts(n.world_in),
	            texts(n.moc_in)};
}

/** Copies the exports, from the tree or from a callback's parts.
 *
 * @param e  The exports.
 * @return   Them. */
template <class CExports>
Exports exports(const CExports &e)
{
	return Exports{texts(e.world_in), texts(e.world_out), texts(e.moc_in),
	               texts(e.moc_out)};
}

/** Copies a node section's types from the tree.
 *
 * @param typed  The types.
 * @param count  How many.
 * @return       Them. */
inline std::vector<Typed> types(const tcs_config_typed *typed,
                                std::size_t count)
{
	std::vector<Typed> out;
	for (std::size_t i = 0; i < count; i++) {
		Typed t{static_cast<Section>(typed[i].section),
		        typed[i].node_type,
		        {}};
		for (std::size_t j = 0; j < typed[i].node_count; j++)
			t.nodes.push_back(node(typed[i].nodes[j]));
		out.push_back(std::move(t));
	}
	return out;
}

/** Turns a C tree into C++ values.
 *
 * @param c  The tree.
 * @return   Its values. */
inline File file(const tcs_config &c)
{
	File f;
	f.xml_schema_namespace = maybe(c.xml_schema_namespace);
	f.xml_schema_location = maybe(c.xml_schema_location);
	f.description = maybe(c.description);
	for (std::size_t i = 0; i < c.include_count; i++)
		f.include.push_back(
			Include{c.include[i].subdiagram, c.include[i].path});
	if (c.exports != nullptr)
		f.exports = exports(*c.exports);
	if (c.has_tcspecial) {
		f.tcspecial.emplace();
		for (std::size_t i = 0; i < c.tcspecial_count; i++) {
			const tcs_config_setting &e = c.tcspecial[i];
			f.tcspecial->push_back(Setting{e.key, maybe(e.value),
			                               pairs(e.mapping)});
		}
	}
	for (std::size_t i = 0; i < c.device_group_count; i++)
		f.device_groups.push_back(Group{c.device_groups[i].name,
				c.device_groups[i].polling_interval});
	f.gateways = types(c.gateways, c.gateway_count);
	f.vehicle = types(c.vehicle, c.vehicle_count);
	f.devices = types(c.devices, c.device_count);
	for (std::size_t i = 0; i < c.command_count; i++)
		f.commands.push_back(
			Command{c.commands[i].from, c.commands[i].sets});
	if (c.editor != nullptr) {
		f.editor.emplace();
		for (std::size_t i = 0; i < c.editor->node_count; i++) {
			const tcs_config_placed &p = c.editor->nodes[i];
			f.editor->nodes.push_back(Placed{p.node, p.x, p.y});
		}
		for (std::size_t i = 0; i < c.editor->set_aside_count; i++) {
			const tcs_config_aside &a = c.editor->set_aside[i];
			f.editor->set_aside.push_back(Aside{a.node, a.concern});
		}
	}
	return f;
}

/* A value a handler made, held for the reader as a handle until the
 * method of the thing that holds it takes it. */
struct Held {
	/** Frees the value, of whatever type it is. */
	virtual ~Held() = default;
};

/* A value of type T, held. */
template <class T>
struct HeldOf : Held {
	T value; /* the value */

	/** Holds a value.
	 *
	 * @param v  The value. */
	explicit HeldOf(T &&v) : value(std::move(v))
	{
	}
};

/* What every callback of a C++ handler is given: the handler, and the
 * first exception a method threw, which the parse throws again. */
template <class H>
struct Context {
	H &handler;               /* the handler */
	std::exception_ptr error; /* what a method threw, if one did */
};

/** Takes what the methods made of a list of parts, which are now the
 * caller's.
 *
 * @param handles  The reader's handles.
 * @return         The values. */
template <class T>
std::vector<T> taken(const tcs_handles &handles)
{
	std::vector<T> out;
	for (std::size_t i = 0; i < handles.count; i++) {
		HeldOf<T> *held = static_cast<HeldOf<T> *>(handles.items[i]);
		out.push_back(std::move(held->value));
		delete held;
	}
	return out;
}

/** Takes what a method made of a part that may be absent.
 *
 * @param handle  The reader's handle, or NULL.
 * @return        The value, or nothing. */
template <class T>
std::optional<T> taken_one(void *handle)
{
	if (handle == nullptr)
		return std::nullopt;
	HeldOf<T> *held = static_cast<HeldOf<T> *>(handle);
	std::optional<T> out(std::move(held->value));
	delete held;
	return out;
}

/** Calls a method for a callback, holding what it makes, and turning what
 * it throws into a refusal.
 *
 * @param context  The callback's context.
 * @param made     Where the handle goes.
 * @param call     Calls the method, given the handler.
 * @return         0, or 1 where the method threw. */
template <class H, class F>
int calling(void *context, void **made, F call)
{
	Context<H> *c = static_cast<Context<H> *>(context);
	try {
		auto value = call(c->handler);
		*made = new HeldOf<decltype(value)>(std::move(value));
		return 0;
	} catch (const std::exception &e) {
		if (!c->error)
			c->error = std::current_exception();
		tcs_handler_refuse(e.what());
	} catch (...) {
		if (!c->error)
			c->error = std::current_exception();
		tcs_handler_refuse("refused");
	}
	return 1;
}

/** Frees a value the reader never handed on.
 *
 * @param context  Unused.
 * @param made     The handle. */
inline void dropped(void *context, void *made)
{
	(void)context;
	delete static_cast<Held *>(made);
}

/** Gives an XML part's position.
 *
 * @param at  The position.
 * @return    It. */
inline std::optional<Position> position(const tcs_position &at)
{
	return Position{at.line, at.column};
}

/* The types a handler's methods make, worked out from their returns. */
template <class H>
struct Made {
	/* Where a part starts, as a method is given it. */
	using At = std::optional<Position>;
	/* What it makes of an include. */
	using Include = decltype(std::declval<H &>().include(
		std::declval<const config::Include &>(), std::declval<At>()));
	/* Of the exports. */
	using Exports = decltype(std::declval<H &>().exports(
		std::declval<const config::Exports &>(), std::declval<At>()));
	/* Of an entry of tcspecial. */
	using Setting = decltype(std::declval<H &>().setting(
		std::declval<const config::Setting &>(), std::declval<At>()));
	/* Of a device group. */
	using Group = decltype(std::declval<H &>().group(
		std::declval<const config::Group &>(), std::declval<At>()));
	/* Of a node. */
	using Node = decltype(std::declval<H &>().node(
		std::declval<const config::Node &>(), std::declval<At>()));
	/* Of a type and its nodes. */
	using Typed = decltype(std::declval<H &>().typed(
		std::declval<TypedParts<Node> &&>()));
	/* Of a command binding. */
	using Command = decltype(std::declval<H &>().command(
		std::declval<const config::Command &>(), std::declval<At>()));
	/* Of where the editor drew a node. */
	using Placed = decltype(std::declval<H &>().placed(
		std::declval<const config::Placed &>(), std::declval<At>()));
	/* Of a concern set aside. */
	using Aside = decltype(std::declval<H &>().aside(
		std::declval<const config::Aside &>(), std::declval<At>()));
	/* Of the editor's section. */
	using Editor = decltype(std::declval<H &>().editor(
		std::declval<EditorParts<Placed, Aside> &&>()));
	/* The parts of the file it is given. */
	using FileParts = config::FileParts<Include, Exports, Setting, Group,
	                                    Typed, Command, Editor>;
	/* Of the whole file. */
	using File = decltype(std::declval<H &>().file(
		std::declval<FileParts &&>()));
};

/** Gives a C callback's parts that are not XML's a position of none.
 *
 * @param p  The parts.
 * @return   Nothing. */
template <class P>
std::optional<Position> at_of(const P &p, long)
{
	(void)p;
	return std::nullopt;
}

/** Gives an XML callback's parts their position.
 *
 * @param p  The parts.
 * @return   Where the element starts. */
template <class P>
auto at_of(const P &p, int) -> decltype(position(p.at))
{
	return position(p.at);
}

/** Fills a C handler table, of either language, with callbacks that call
 * a C++ handler's methods.
 *
 * Table, the C table's type; IncludeP and the rest, the C parts' types;
 * key, the member a setting's name is in, and the rest the members whose
 * names differ between the languages.
 *
 * @param table  The table. */
template <class H, class M, class Table, class IncludeP, class ExportsP,
          class SettingP, class GroupP, class NodeP, class TypedP,
          class CommandP, class PlacedP, class AsideP, class EditorP,
          class FileP, class Names>
void fill(Table &table)
{
	table.include = [](void *c, const IncludeP *p, void **made) {
		return calling<H>(c, made, [p](H &h) {
			return h.include(
				config::Include{Names::subdiagram(*p), p->path},
				at_of(*p, 0));
		});
	};
	table.exports = [](void *c, const ExportsP *p, void **made) {
		return calling<H>(c, made, [p](H &h) {
			return h.exports(detail::exports(*p), at_of(*p, 0));
		});
	};
	table.setting = [](void *c, const SettingP *p, void **made) {
		return calling<H>(c, made, [p](H &h) {
			return h.setting(
				config::Setting{Names::key(*p), maybe(p->value),
			                        Names::mapping(*p)},
				at_of(*p, 0));
		});
	};
	table.group = [](void *c, const GroupP *p, void **made) {
		return calling<H>(c, made, [p](H &h) {
			return h.group(config::Group{p->name,
			                             p->polling_interval},
			               at_of(*p, 0));
		});
	};
	table.node = [](void *c, const NodeP *p, void **made) {
		return calling<H>(c, made, [p](H &h) {
			return h.node(detail::node(*p), at_of(*p, 0));
		});
	};
	table.typed = [](void *c, const TypedP *p, void **made) {
		std::vector<typename M::Node> nodes =
			taken<typename M::Node>(p->nodes);
		return calling<H>(c, made, [p, &nodes](H &h) {
			return h.typed(TypedParts<typename M::Node>{
				static_cast<Section>(p->section),
				Names::node_type(*p), std::move(nodes),
				at_of(*p, 0)});
		});
	};
	table.command = [](void *c, const CommandP *p, void **made) {
		return calling<H>(c, made, [p](H &h) {
			return h.command(config::Command{p->from, p->sets},
			                 at_of(*p, 0));
		});
	};
	table.placed = [](void *c, const PlacedP *p, void **made) {
		return calling<H>(c, made, [p](H &h) {
			return h.placed(
				config::Placed{Names::node(*p), p->x, p->y},
				at_of(*p, 0));
		});
	};
	table.aside = [](void *c, const AsideP *p, void **made) {
		return calling<H>(c, made, [p](H &h) {
			return h.aside(
				config::Aside{Names::node(*p), p->concern},
				at_of(*p, 0));
		});
	};
	table.editor = [](void *c, const EditorP *p, void **made) {
		using Parts =
			EditorParts<typename M::Placed, typename M::Aside>;
		Parts parts{taken<typename M::Placed>(p->nodes),
		            taken<typename M::Aside>(p->set_aside),
		            at_of(*p, 0)};
		return calling<H>(c, made, [&parts](H &h) {
			return h.editor(std::move(parts));
		});
	};
	table.file = [](void *c, const FileP *p, void **made) {
		typename M::FileParts parts{
			Names::schema_namespace(*p),
			Names::schema_location(*p),
			maybe(p->description),
			taken<typename M::Include>(p->include),
			taken_one<typename M::Exports>(p->exports),
			std::nullopt,
			taken<typename M::Group>(p->device_groups),
			taken<typename M::Typed>(p->gateways),
			taken<typename M::Typed>(p->vehicle),
			taken<typename M::Typed>(p->devices),
			taken<typename M::Command>(p->commands),
			taken_one<typename M::Editor>(p->editor),
			at_of(*p, 0)};
		std::vector<typename M::Setting> settings =
			taken<typename M::Setting>(p->tcspecial);
		if (p->has_tcspecial)
			parts.tcspecial = std::move(settings);
		return calling<H>(c, made, [&parts](H &h) {
			return h.file(std::move(parts));
		});
	};
	table.drop = dropped;
}

/* The members whose names differ in YAML's parts. */
struct YamlNames {
	/** Gives an include's subdiagram.
	 *
	 * @param p  An include's parts.
	 * @return   Its subdiagram's name. */
	static const char *subdiagram(const tcs_yaml_include &p)
	{
		return p.subdiagram;
	}

	/** Gives an entry of tcspecial's name.
	 *
	 * @param p  An entry's parts.
	 * @return   Its name. */
	static const char *key(const tcs_yaml_setting &p)
	{
		return p.key;
	}

	/** Gives an entry of tcspecial's names and values.
	 *
	 * @param p  An entry's parts.
	 * @return   Its names and values, for a mapping. */
	static std::vector<Pair> mapping(const tcs_yaml_setting &p)
	{
		return pairs(p.mapping);
	}

	/** Gives a type's name.
	 *
	 * @param p  A type's parts.
	 * @return   The type. */
	static const char *node_type(const tcs_yaml_typed &p)
	{
		return p.node_type;
	}

	/** Gives the node a placing is about.
	 *
	 * @param p  A placing's parts.
	 * @return   Its node. */
	static const char *node(const tcs_yaml_placed &p)
	{
		return p.node;
	}

	/** Gives the node a concern is about.
	 *
	 * @param p  A concern's parts.
	 * @return   Its node. */
	static const char *node(const tcs_yaml_aside &p)
	{
		return p.node;
	}

	/** Gives the file's xmlns:xsi.
	 *
	 * @param p  The file's parts.
	 * @return   Nothing: YAML has none. */
	static std::optional<std::string> schema_namespace(
		const tcs_yaml_file &p)
	{
		(void)p;
		return std::nullopt;
	}

	/** Gives the file's schema.
	 *
	 * @param p  The file's parts.
	 * @return   Nothing: YAML has none. */
	static std::optional<std::string> schema_location(
		const tcs_yaml_file &p)
	{
		(void)p;
		return std::nullopt;
	}
};

/* The members whose names differ in XML's parts. */
struct XmlNames {
	/** Gives an include's subdiagram.
	 *
	 * @param p  An include's parts.
	 * @return   Its subdiagram's name. */
	static const char *subdiagram(const tcs_xml_include &p)
	{
		return p.name;
	}

	/** Gives an entry of tcspecial's name.
	 *
	 * @param p  An entry's parts.
	 * @return   Its name. */
	static const char *key(const tcs_xml_setting &p)
	{
		return p.element;
	}

	/** Gives an entry of tcspecial's names and values.
	 *
	 * @param p  An entry's parts.
	 * @return   Its names and values, for a mapping. */
	static std::vector<Pair> mapping(const tcs_xml_setting &p)
	{
		return pairs(p.elements);
	}

	/** Gives a type's name.
	 *
	 * @param p  A type's parts.
	 * @return   The type. */
	static const char *node_type(const tcs_xml_typed &p)
	{
		return p.name;
	}

	/** Gives the node a placing is about.
	 *
	 * @param p  A placing's parts.
	 * @return   Its node. */
	static const char *node(const tcs_xml_placed &p)
	{
		return p.name;
	}

	/** Gives the node a concern is about.
	 *
	 * @param p  A concern's parts.
	 * @return   Its node. */
	static const char *node(const tcs_xml_aside &p)
	{
		return p.name;
	}

	/** Gives the file's xmlns:xsi.
	 *
	 * @param p  The file's parts.
	 * @return   It, or nothing. */
	static std::optional<std::string> schema_namespace(
		const tcs_xml_file &p)
	{
		return maybe(p.xml_schema_namespace);
	}

	/** Gives the file's schema.
	 *
	 * @param p  The file's parts.
	 * @return   It, or nothing. */
	static std::optional<std::string> schema_location(const tcs_xml_file &p)
	{
		return maybe(p.xml_schema_location);
	}
};

} /* namespace detail */

/** Reads a configuration's text into a tree of C++ values.
 *
 * @param text    The file's text.
 * @param format  Its language, as its extension says.
 * @return        What it says.
 * @throws Refused  Where the reader refuses it, saying why and where. */
inline File read(const std::string &text, Format format)
{
	const tcs_config *c = nullptr;
	if (tcs_config_parse(text.c_str(), static_cast<int>(format), &c) != 0)
		throw Refused(tcs_last_error());
	try {
		File f = detail::file(*c);
		tcs_config_free(c);
		return f;
	} catch (...) {
		tcs_config_free(c);
		throw;
	}
}

/** Reads a configuration's text through a handler, whose methods are
 * called for each part, inner parts first: a node's before its type's,
 * every part's before the file's. Each method is given the part's values
 * and, in XML, where it starts; what it returns is handed to the method of
 * the part that holds it.
 *
 * The handler has these methods, each returning a type of its own:
 * include, exports, setting, group, node, command, placed and aside, each
 * given (const Part &, std::optional<Position>), Part being the type of
 * this namespace of that name; typed, given TypedParts of what node makes;
 * editor, given EditorParts of what placed and aside make; and file, given
 * FileParts of what the others make. What file returns, parse returns.
 *
 * @param text     The file's text.
 * @param format   Its language, as its extension says.
 * @param handler  The handler.
 * @return         What its file method made.
 * @throws Refused  Where the reader refuses the file, saying why and where.
 * @throws ...      What a method threw, which stops the reading. */
template <class H>
typename detail::Made<H>::File parse(const std::string &text, Format format,
                                     H &handler)
{
	using M = detail::Made<H>;
	detail::Context<H> context{handler, nullptr};
	void *made = nullptr;
	int read;
	if (format == Format::Yaml) {
		tcs_yaml_handler table;
		detail::fill<H, M, tcs_yaml_handler, tcs_yaml_include,
		             tcs_yaml_exports, tcs_yaml_setting, tcs_yaml_group,
		             tcs_yaml_node, tcs_yaml_typed, tcs_yaml_command,
		             tcs_yaml_placed, tcs_yaml_aside, tcs_yaml_editor,
		             tcs_yaml_file, detail::YamlNames>(table);
		read = tcs_yaml_parse(text.c_str(), &table, &context, &made);
	} else {
		tcs_xml_handler table;
		detail::fill<H, M, tcs_xml_handler, tcs_xml_include,
		             tcs_xml_exports, tcs_xml_setting, tcs_xml_group,
		             tcs_xml_node, tcs_xml_typed, tcs_xml_command,
		             tcs_xml_placed, tcs_xml_aside, tcs_xml_editor,
		             tcs_xml_file, detail::XmlNames>(table);
		read = tcs_xml_parse(text.c_str(), &table, &context, &made);
	}
	if (read != 0) {
		if (context.error)
			std::rethrow_exception(context.error);
		throw Refused(tcs_last_error());
	}
	std::optional<typename M::File> file =
		detail::taken_one<typename M::File>(made);
	return std::move(*file);
}

} /* namespace config */
} /* namespace tcs */

#endif /* C++17 */

#endif /* TCSMOC_C_H */
