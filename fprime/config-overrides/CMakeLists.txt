# The project's overrides of F´'s configuration, registered as F´'s user
# manual describes under "Overriding Configuration in a Project": each file
# here replaces F´'s file of the same name in the build cache, for the
# framework, the TcsBridge component and BridgeTest alike. The directory is
# not named config/, which would shadow F´'s own, as that manual explains.
#
# FpConstants.fpp raises FW_CMD_STRING_MAX_SIZE to 64, for the SHA-256
# digest RESTART_ARM and RESTART carry: see the file's header.
register_fprime_config(
        TcsConfigOverrides
    CONFIGURATION_OVERRIDES
        "${CMAKE_CURRENT_LIST_DIR}/FpConstants.fpp"
    INTERFACE
)
