//! The makers and parts TCS knows: the one statement of what each part is.
//!
//! A configuration writes each hardware node under its type, then its maker,
//! then its part number -- `- type i2c:`, `- manufacturer ti:`, `- part
//! ina226:` -- and this is what those names are checked against: which makers
//! there are, which parts each makes, which kinds of node a part can be, and
//! the addresses it can answer at. See "Devices by Maker and Part" in
//! `docs/tcspecial-design.rst`.
//!
//! A part need not be here to be flown. A maker nobody knows is
//! [`UNKNOWN`]; a part number nobody knows is [`UNK_PREFIX`] and a number,
//! `unk-1`; and a real part number this table does not have is accepted under
//! its maker. None of those is checked against anything, and `tcs-verify
//! --summary` lists them, so what a configuration flies unchecked is in one
//! place. What is here is checked.
//!
//! Each part is one that its field uses, and each fact is from its datasheet,
//! as `docs/simulated-parts.rst` gives them. A fact that could not be checked
//! there is left out rather than guessed: an empty address list means the
//! addresses are not checked, not that there are none.
//!
//! [`UNKNOWN`]: crate::node::chip::UNKNOWN
//! [`UNK_PREFIX`]: crate::node::chip::UNK_PREFIX

use crate::graph::role::Role;
use crate::types::DHType;

/// The maker written for a part whose maker is not known.
pub const UNKNOWN: &str = "unknown";

/// What a part number whose number is not known begins with: `unk-` and a
/// whole number, `unk-1`, `unk-2`.
pub const UNK_PREFIX: &str = "unk-";

/// A maker of parts, and the parts of it TCS knows.
#[derive(Debug)]
pub struct Maker {
    /// What a configuration writes for it: `ti`.
    pub name: &'static str,
    /// What it is called, for a message: `Texas Instruments`.
    pub called: &'static str,
    /// Its parts TCS knows, in name order.
    pub parts: &'static [Part],
}

/// One part, as its datasheet gives it.
#[derive(Debug)]
pub struct Part {
    /// Its number, as a configuration writes it: `ina226`.
    pub number: &'static str,
    /// What its maker calls it, as its datasheet's title does: `INA226`.
    pub called: &'static str,
    /// What it is, for a message and the summary: `current and power
    /// monitor`.
    pub what: &'static str,
    /// Where its datasheet is, for tcs-cfge's Datasheet button: its maker's
    /// copy, or a kept copy where the maker's is gone. Empty where no
    /// address is known that answers.
    pub datasheet: &'static str,
    /// Whether it is read, driven or both, as its datasheet says: a part
    /// that both reports and takes commands is a sensor/actuator. What a
    /// node of it is in a configuration is still
    /// [`crate::graph::role::role`]'s to say, from what it is joined to.
    pub role: Role,
    /// The kinds of node it can be, in [`DHType::ALL`]'s order.
    pub kinds: &'static [DHType],
    /// The I2C addresses it can answer at, as inclusive ranges, for a node of
    /// a kind reached as `i2c`; empty where they are not checked.
    pub i2c_addresses: &'static [(u16, u16)],
    /// Its registers, in number order, for a register-mapped part; empty
    /// where they are not stated, and a node's `setup` and `reads` are then
    /// not checked.
    pub registers: &'static [Register],
    /// What it measures, for a part tcs-sim simulates as a chip: each a
    /// terminal of the physical model its simulator-file entry's `connects`
    /// joins. Empty for a part tcs-sim does not simulate as a chip.
    pub measures: &'static [Measured],
    /// The settings its simulator-file entry gives, the board's and not the
    /// part's, such as an INA226's shunt; each is required.
    pub settings: &'static [&'static str],
}

/// One thing a simulated chip measures.
#[derive(Debug)]
pub struct Measured {
    /// Its name, as `connects` writes it: `bus_voltage`.
    pub name: &'static str,
    /// The unit the terminal it is joined to must be in.
    pub unit: crate::unit::Unit,
}

/// The parts tcs-sim simulates as chips, for a message: `ti ina226`.
///
/// # Returns
///
/// Each, its maker and its number, joined by commas.
pub fn simulated_chips() -> String {
    MAKERS
        .iter()
        .flat_map(|maker| {
            maker
                .parts
                .iter()
                .filter(|part| !part.measures.is_empty())
                .map(move |part| format!("{} {}", maker.name, part.number))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// One register of a part, as its datasheet gives it.
#[derive(Debug)]
pub struct Register {
    /// Its number, its pointer: `0x02`.
    pub number: u8,
    /// What the datasheet calls it: `bus voltage`.
    pub name: &'static str,
    /// How many bytes it is.
    pub bytes: u8,
    /// Whether the vehicle may write it.
    pub writable: bool,
}

/// What the INA226 measures: the voltage of the bus it is on, and the
/// current through its shunt.
const INA226_MEASURES: &[Measured] = &[
    Measured {
        name: "bus_voltage",
        unit: crate::unit::Unit::Volt,
    },
    Measured {
        name: "current",
        unit: crate::unit::Unit::Ampere,
    },
];

/// The INA226's registers: all sixteen bits, and the configuration,
/// calibration, mask/enable and alert limit the ones it lets be written.
const INA226_REGISTERS: &[Register] = &[
    Register {
        number: 0x00,
        name: "configuration",
        bytes: 2,
        writable: true,
    },
    Register {
        number: 0x01,
        name: "shunt voltage",
        bytes: 2,
        writable: false,
    },
    Register {
        number: 0x02,
        name: "bus voltage",
        bytes: 2,
        writable: false,
    },
    Register {
        number: 0x03,
        name: "power",
        bytes: 2,
        writable: false,
    },
    Register {
        number: 0x04,
        name: "current",
        bytes: 2,
        writable: false,
    },
    Register {
        number: 0x05,
        name: "calibration",
        bytes: 2,
        writable: true,
    },
    Register {
        number: 0x06,
        name: "mask/enable",
        bytes: 2,
        writable: true,
    },
    Register {
        number: 0x07,
        name: "alert limit",
        bytes: 2,
        writable: true,
    },
    Register {
        number: 0xFE,
        name: "manufacturer ID",
        bytes: 2,
        writable: false,
    },
    Register {
        number: 0xFF,
        name: "die ID",
        bytes: 2,
        writable: false,
    },
];

/// Every maker TCS knows, in name order, each with its parts.
pub const MAKERS: &[Maker] = &[
    Maker {
        name: "aanderaa",
        called: "Aanderaa",
        parts: &[Part {
            number: "4831",
            called: "Oxygen Optode 4831",
            what: "dissolved oxygen optode",
            datasheet: "https://www.aanderaa.com/media/pdfs/d403_aanderaa_oxygen_sensor_4831_4831f.pdf",
            role: Role::Sensor,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "adi",
        called: "Analog Devices",
        parts: &[
            Part {
                number: "ad5686r",
                called: "AD5686R",
                what: "quad 16-bit DAC",
                datasheet: "",
                role: Role::Actuator,
                kinds: &[DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ad7124-4",
                called: "AD7124-4",
                what: "24-bit sigma-delta ADC",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "adt7420",
                called: "ADT7420",
                what: "16-bit temperature sensor",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::I2cTmass],
                i2c_addresses: &[(0x48, 0x4b)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "adxl345",
                called: "ADXL345",
                what: "three-axis accelerometer",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x1d, 0x1d), (0x53, 0x53)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "adxl355",
                called: "ADXL355",
                what: "low-noise three-axis accelerometer",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x1d, 0x1d), (0x53, 0x53)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ds3231",
                called: "DS3231",
                what: "temperature-compensated real-time clock",
                datasheet: "",
                role: Role::SensorActuator,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x68, 0x68)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ltc2945",
                called: "LTC2945",
                what: "wide-range power monitor",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x67, 0x6f)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ltc2991",
                called: "LTC2991",
                what: "octal voltage, current and temperature monitor",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x48, 0x4f)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "max17048",
                called: "MAX17048",
                what: "one-cell fuel gauge",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x36, 0x36)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "max31856",
                called: "MAX31856",
                what: "thermocouple-to-digital converter",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::Spi, DHType::SpiTmass],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "max31865",
                called: "MAX31865",
                what: "RTD-to-digital converter",
                datasheet: "",
                role: Role::Sensor,
                kinds: &[DHType::Spi, DHType::SpiTmass],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "allegro",
        called: "Allegro MicroSystems",
        parts: &[Part {
            number: "a1120",
            called: "A1120",
            what: "unipolar Hall switch",
            datasheet: "https://www.allegromicro.com/-/media/files/datasheets/a112x-datasheet.pdf",
            role: Role::Sensor,
            kinds: &[DHType::GpioIn],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "ams-osram",
        called: "ams OSRAM",
        parts: &[
            Part {
                number: "as5048a",
                called: "AS5048A",
                what: "14-bit magnetic angle sensor",
                datasheet: "https://www.infineon.com/row/public/documents/24/49/infineon-as5048a-as5048b-datasheet-en.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "as5600",
                called: "AS5600",
                what: "12-bit magnetic angle sensor",
                datasheet: "https://www.infineon.com/assets/row/public/documents/24/49/infineon-as5600-datasheet-en.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x36, 0x36)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "basicmicro",
        called: "Basicmicro",
        parts: &[Part {
            number: "roboclaw-2x30a",
            called: "RoboClaw 2x30A",
            what: "dual brushed motor controller",
            datasheet: "https://downloads.basicmicro.com/docs/roboclaw_datasheet_2x30A.pdf",
            role: Role::SensorActuator,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "benewake",
        called: "Benewake",
        parts: &[Part {
            number: "tf-luna",
            called: "TF-Luna",
            what: "laser rangefinder",
            datasheet: "https://files.seeedstudio.com/wiki/Grove-TF_Mini_LiDAR/res/SJ-PM-TF-Luna-A03-Product-Manual.pdf",
            role: Role::Sensor,
            kinds: &[DHType::Serial, DHType::I2c],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "blue-robotics",
        called: "Blue Robotics",
        parts: &[
            Part {
                number: "ping2",
                called: "Ping Sonar Altimeter and Echosounder",
                what: "sonar altimeter and echosounder",
                datasheet: "https://bluerobotics.com/store/sonars/echosounders/ping-sonar-r2-rp/",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ping360",
                called: "Ping360",
                what: "scanning imaging sonar",
                datasheet: "https://bluerobotics.com/store/sonars/imaging-sonars/ping360-sonar-r1-rp/",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "power-sense-module",
                called: "Power Sense Module",
                what: "analog voltage and current sensor",
                datasheet: "https://bluerobotics.com/store/comm-control-power/elec-packages/psm-asm-r2-rp/",
                role: Role::Sensor,
                kinds: &[DHType::Iio],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "sos-leak-sensor",
                called: "SOS Leak Sensor",
                what: "leak sensor",
                datasheet: "https://bluerobotics.com/store/comm-control-power/control/sos-leak-sensor/",
                role: Role::Sensor,
                kinds: &[DHType::GpioIn, DHType::GpioInout],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "bosch",
        called: "Bosch Sensortec",
        parts: &[
            Part {
                number: "bme280",
                called: "BME280",
                what: "pressure, temperature and humidity sensor",
                datasheet: "https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bme280-ds002.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x76, 0x77)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "bme688",
                called: "BME688",
                what: "pressure, temperature, humidity and gas sensor",
                datasheet: "https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bme688-ds000.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x76, 0x77)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "bmi088",
                called: "BMI088",
                what: "six-axis inertial measurement unit",
                datasheet: "https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bmi088-ds001.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x18, 0x19), (0x68, 0x69)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "bmp388",
                called: "BMP388",
                what: "barometric pressure sensor",
                datasheet: "https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bmp388-ds001.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x76, 0x77)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "bmp390",
                called: "BMP390",
                what: "barometric pressure sensor",
                datasheet: "https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bmp390-ds002.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x76, 0x77)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "bno055",
                called: "BNO055",
                what: "nine-axis orientation sensor",
                datasheet: "https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bno055-ds000.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Serial, DHType::I2c],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "garmin",
        called: "Garmin",
        parts: &[Part {
            number: "lidar-lite-v3",
            called: "LIDAR-Lite v3",
            what: "laser rangefinder",
            datasheet: "https://static.garmin.com/pumac/LIDAR_Lite_v3_Operation_Manual_and_Technical_Specifications.pdf",
            role: Role::Sensor,
            kinds: &[DHType::I2c],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "gill",
        called: "Gill Instruments",
        parts: &[Part {
            number: "windsonic-m",
            called: "WindSonic M",
            what: "ultrasonic wind sensor",
            datasheet: "https://gillinstruments.com/windsonic-m/",
            role: Role::Sensor,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "gomspace",
        called: "GomSpace",
        parts: &[Part {
            number: "nanopower-p31u",
            called: "NanoPower P31u",
            what: "power system",
            datasheet: "",
            role: Role::SensorActuator,
            kinds: &[DHType::I2c],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "iridium",
        called: "Iridium",
        parts: &[Part {
            number: "9603n",
            called: "Iridium 9603N",
            what: "Short Burst Data satellite modem",
            datasheet: "https://cdn.sparkfun.com/assets/6/8/6/6/d/DEV_Iridium_9603-9603N_Developers_Guide__v2.2__1_.pdf",
            role: Role::SensorActuator,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "isispace",
        called: "ISISpace",
        parts: &[Part {
            number: "ants",
            called: "ANTS",
            what: "antenna system",
            datasheet: "",
            role: Role::SensorActuator,
            kinds: &[DHType::I2c],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "memsic",
        called: "Memsic",
        parts: &[Part {
            number: "mmc5983ma",
            called: "MMC5983MA",
            what: "three-axis magnetometer",
            datasheet: "https://www.memsic.com/Public/Uploads/uploadfile/files/20220119/MMC5983MADatasheetRevA.pdf",
            role: Role::Sensor,
            kinds: &[DHType::I2c, DHType::Spi],
            i2c_addresses: &[(0x30, 0x30)],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "micro-crystal",
        called: "Micro Crystal",
        parts: &[Part {
            number: "rv-3028-c7",
            called: "RV-3028-C7",
            what: "very-low-power real-time clock",
            datasheet: "https://www.microcrystal.com/fileadmin/Media/Products/RTC/App.Manual/RV-3028-C7_App-Manual.pdf",
            role: Role::SensorActuator,
            kinds: &[DHType::I2c],
            i2c_addresses: &[(0x52, 0x52)],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "microchip",
        called: "Microchip Technology",
        parts: &[
            Part {
                number: "24lc256",
                called: "24LC256",
                what: "256 Kbit EEPROM",
                datasheet: "https://ww1.microchip.com/downloads/en/DeviceDoc/24AA256-24LC256-24FC256-Data-Sheet-20001203W.pdf",
                role: Role::SensorActuator,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x50, 0x57)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "mcp23017",
                called: "MCP23017",
                what: "16-bit I/O expander",
                datasheet: "https://ww1.microchip.com/downloads/en/devicedoc/20001952c.pdf",
                role: Role::SensorActuator,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x20, 0x27)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "mcp3208",
                called: "MCP3208",
                what: "12-bit SAR ADC",
                datasheet: "https://ww1.microchip.com/downloads/en/DeviceDoc/21298e.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "mcp4725",
                called: "MCP4725",
                what: "12-bit DAC with EEPROM",
                datasheet: "https://ww1.microchip.com/downloads/en/devicedoc/22039d.pdf",
                role: Role::Actuator,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x60, 0x67)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "mcp9808",
                called: "MCP9808",
                what: "temperature sensor",
                datasheet: "https://ww1.microchip.com/downloads/en/DeviceDoc/25095A.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::I2cTmass],
                i2c_addresses: &[(0x18, 0x1f)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "movella",
        called: "Movella (Xsens)",
        parts: &[Part {
            number: "mti-630",
            called: "MTi-630",
            what: "attitude and heading reference system",
            datasheet: "https://www.xsens.com/hubfs/MTi%20product%20leaflet_07022025_MTi-630.pdf",
            role: Role::Sensor,
            kinds: &[DHType::Serial, DHType::Can],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "nortek",
        called: "Nortek",
        parts: &[Part {
            number: "signature1000",
            called: "Signature1000",
            what: "acoustic Doppler current profiler",
            datasheet: "https://www.nortekgroup.com/products/signature-1000",
            role: Role::Sensor,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "novatel",
        called: "NovAtel",
        parts: &[
            Part {
                number: "oem719",
                called: "OEM719",
                what: "multi-frequency GNSS receiver",
                datasheet: "https://docs.novatel.com/OEM7/Content/Technical_Specs_Receiver/OEM719_Specifications.htm",
                role: Role::Sensor,
                kinds: &[DHType::Serial, DHType::Can],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "smart7",
                called: "SMART7",
                what: "GNSS receiver and antenna",
                datasheet: "https://docs.novatel.com/OEM7/Content/Technical_Specs_Receiver/SMART7_Specifications.htm",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "nxp",
        called: "NXP Semiconductors",
        parts: &[
            Part {
                number: "lm75b",
                called: "LM75B",
                what: "temperature sensor",
                datasheet: "https://cache.nxp.com/docs/en/data-sheet/LM75B.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::I2cTmass],
                i2c_addresses: &[(0x48, 0x4f)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "pca9685",
                called: "PCA9685",
                what: "16-channel PWM controller",
                datasheet: "https://cache.nxp.com/docs/en/data-sheet/PCA9685.pdf",
                role: Role::Actuator,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x40, 0x7f)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "odrive",
        called: "ODrive Robotics",
        parts: &[Part {
            number: "odrive-s1",
            called: "ODrive S1",
            what: "brushless motor controller",
            datasheet: "https://docs.odriverobotics.com/v/latest/hardware/s1-datasheet.html",
            role: Role::SensorActuator,
            kinds: &[DHType::Serial, DHType::Can],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "pni",
        called: "PNI Sensor",
        parts: &[Part {
            number: "rm3100",
            called: "RM3100",
            what: "magnetometer",
            datasheet: "https://www.tri-m.com/products/pni/RM3100-User-Manual.pdf",
            role: Role::Sensor,
            kinds: &[DHType::I2c, DHType::Spi],
            i2c_addresses: &[(0x20, 0x23)],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "rbr",
        called: "RBR",
        parts: &[Part {
            number: "legato3",
            called: "RBRlegato3",
            what: "conductivity, temperature and depth sensor",
            datasheet: "",
            role: Role::Sensor,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "rfdesign",
        called: "RFDesign",
        parts: &[Part {
            number: "rfd900x",
            called: "RFD900x",
            what: "telemetry radio",
            datasheet: "https://files.rfdesign.com.au/Files/documents/RFD900x%20DataSheet%20V1.2.pdf",
            role: Role::SensorActuator,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "robotis",
        called: "ROBOTIS",
        parts: &[Part {
            number: "xm430-w350",
            called: "Dynamixel XM430-W350",
            what: "smart servo",
            datasheet: "https://emanual.robotis.com/docs/en/dxl/x/xm430-w350/",
            role: Role::SensorActuator,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "rocket-lab",
        called: "Rocket Lab",
        parts: &[Part {
            number: "st-16rt2",
            called: "ST-16RT2",
            what: "star tracker",
            datasheet: "https://www.rocketlab.co.nz/assets/Uploads/ST-16RT2-ICD.pdf",
            role: Role::Sensor,
            kinds: &[DHType::Serial, DHType::Can],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "safran",
        called: "Safran",
        parts: &[
            Part {
                number: "stim210",
                called: "STIM210",
                what: "gyro",
                datasheet: "https://www.safran-navigation-timing.com/wp-content/uploads/2022/12/STIM210_Datasheet.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "stim300",
                called: "STIM300",
                what: "inertial measurement unit",
                datasheet: "https://safran-navigation-timing.com/document/stim300-datasheets/",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "sea-bird",
        called: "Sea-Bird Scientific",
        parts: &[
            Part {
                number: "eco-flbbcd",
                called: "ECO FLBBCD",
                what: "fluorescence, backscatter and CDOM sensor",
                datasheet: "https://www.bodc.ac.uk/data/documents/nodb/pdf/WETLabs_ECO_FLBBCD_webform_20170720.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "gpctd",
                called: "GPCTD",
                what: "glider payload CTD",
                datasheet: "https://www.seabird.com/products/slocum-glider-payload-ctd",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "sbe37",
                called: "SBE 37 MicroCAT",
                what: "moored conductivity, temperature and depth recorder",
                datasheet: "https://www.seabird.com/products/sbe-37-microcat",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "sbe63",
                called: "SBE 63",
                what: "dissolved oxygen sensor",
                datasheet: "https://www.seabird.com/sbe-63-optical-dissolved-oxygen-sensor/product?id=60762467711",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "sensirion",
        called: "Sensirion",
        parts: &[
            Part {
                number: "sgp41",
                called: "SGP41",
                what: "VOC and NOx sensor",
                datasheet: "https://sensirion.com/media/documents/5FE8673C/61E96F50/Sensirion_Gas_Sensors_Datasheet_SGP41.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x59, 0x59)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "sht31",
                called: "SHT31",
                what: "humidity and temperature sensor",
                datasheet: "https://sensirion.com/media/documents/213E6A3B/63A5A569/Datasheet_SHT3x_DIS.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x44, 0x45)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "sht45",
                called: "SHT45",
                what: "humidity and temperature sensor",
                datasheet: "https://sensirion.com/media/documents/33FD6951/6A7C10A0/HT_DS_Datasheet_SHT4x_V7.3.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x44, 0x46)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "slamtec",
        called: "Slamtec",
        parts: &[Part {
            number: "rplidar-a2",
            called: "RPLIDAR A2",
            what: "2D lidar",
            datasheet: "https://www.slamtec.com/en/Lidar/A2Spec",
            role: Role::Sensor,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "st",
        called: "STMicroelectronics",
        parts: &[
            Part {
                number: "lis2mdl",
                called: "LIS2MDL",
                what: "three-axis magnetometer",
                datasheet: "https://www.st.com/resource/en/datasheet/lis2mdl.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x1e, 0x1e)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "lis3mdl",
                called: "LIS3MDL",
                what: "three-axis magnetometer",
                datasheet: "https://www.st.com/resource/en/datasheet/lis3mdl.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x1c, 0x1c), (0x1e, 0x1e)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "lps22hb",
                called: "LPS22HB",
                what: "MEMS barometer",
                datasheet: "https://www.st.com/resource/en/datasheet/lps22hb.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x5c, 0x5d)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "lsm6dso",
                called: "LSM6DSO",
                what: "six-axis inertial measurement unit",
                datasheet: "https://www.st.com/resource/en/datasheet/lsm6dso.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x6a, 0x6b)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "tdk",
        called: "TDK InvenSense",
        parts: &[
            Part {
                number: "icm-20948",
                called: "ICM-20948",
                what: "nine-axis inertial measurement unit",
                datasheet: "https://invensense.tdk.com/wp-content/uploads/2016/06/DS-000189-ICM-20948-v1.3.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x68, 0x69)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "icm-42688-p",
                called: "ICM-42688-P",
                what: "six-axis inertial measurement unit",
                datasheet: "https://invensense.tdk.com/wp-content/uploads/2020/04/ds-000347_icm-42688-p-datasheet.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x68, 0x69)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "te",
        called: "TE Connectivity",
        parts: &[
            Part {
                number: "ms5611-01ba03",
                called: "MS5611-01BA03",
                what: "barometric altimeter",
                datasheet: "https://www.te.com/commerce/DocumentDelivery/DDEController?Action=showdoc&DocId=Data+Sheet%7FMS5611-01BA03%7FB3%7Fpdf%7FEnglish%7FENG_DS_MS5611-01BA03_B3.pdf%7FCAT-BLPS0036",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::Spi],
                i2c_addresses: &[(0x76, 0x77)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ms5837-30ba",
                called: "MS5837-30BA",
                what: "pressure sensor",
                datasheet: "https://www.farnell.com/datasheets/2917217.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x76, 0x76)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "teledyne-flir",
        called: "Teledyne FLIR",
        parts: &[Part {
            number: "lepton-3.5",
            called: "Lepton 3.5",
            what: "radiometric thermal camera core",
            datasheet: "https://oem.flir.com/products/lepton/?model=500-0771-01",
            role: Role::Sensor,
            kinds: &[DHType::Spi],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "teledyne-rdi",
        called: "Teledyne RD Instruments",
        parts: &[
            Part {
                number: "pathfinder",
                called: "Pathfinder DVL",
                what: "Doppler velocity log",
                datasheet: "https://www.teledynemarine.com/en-us/support/SiteAssets/RDI/Manuals%20and%20Guides/Pathfinder/PathFinder_DVL_Guide.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "workhorse-sentinel",
                called: "Workhorse Sentinel ADCP",
                what: "acoustic Doppler current profiler",
                datasheet: "https://www.teledynemarine.com/en-us/support/SiteAssets/RDI/Manuals%20and%20Guides/Workhorse%20II/WorkHorse_Commands_and_Output_Data_Format.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Serial],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "teledyne-webb",
        called: "Teledyne Webb Research",
        parts: &[Part {
            number: "slocum-ejection-weight",
            called: "Slocum ejection weight",
            what: "emergency ejection weight, dropped by a burn wire",
            datasheet: "",
            role: Role::Actuator,
            kinds: &[DHType::GpioOut],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "ti",
        called: "Texas Instruments",
        parts: &[
            Part {
                number: "adc128s102qml-sp",
                called: "ADC128S102QML-SP",
                what: "radiation-hardened 12-bit ADC",
                datasheet: "https://www.ti.com/lit/ds/symlink/adc128s102qml-sp.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ads1115",
                called: "ADS1115",
                what: "16-bit delta-sigma ADC",
                datasheet: "https://www.ti.com/lit/ds/symlink/ads1115.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x48, 0x4b)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ads1248",
                called: "ADS1248",
                what: "24-bit delta-sigma ADC",
                datasheet: "https://www.ti.com/lit/ds/symlink/ads1248.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "bq34z100-r2",
                called: "BQ34Z100-R2",
                what: "multi-cell fuel gauge",
                datasheet: "https://www.ti.com/lit/ds/symlink/bq34z100-r2.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x55, 0x55)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "dac121s101qml-sp",
                called: "DAC121S101QML-SP",
                what: "radiation-hardened 12-bit DAC",
                datasheet: "https://www.ti.com/lit/ds/symlink/dac121s101qml-sp.pdf",
                role: Role::Actuator,
                kinds: &[DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "drv5032",
                called: "DRV5032",
                what: "digital Hall switch",
                datasheet: "https://www.ti.com/lit/ds/symlink/drv5032.pdf",
                role: Role::Sensor,
                kinds: &[DHType::GpioIn],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "drv8833",
                called: "DRV8833",
                what: "dual H-bridge motor driver",
                datasheet: "https://www.ti.com/lit/ds/symlink/drv8833.pdf",
                role: Role::SensorActuator,
                kinds: &[DHType::GpioIn, DHType::GpioOut, DHType::GpioInout],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "drv8871",
                called: "DRV8871",
                what: "brushed-DC H-bridge motor driver",
                datasheet: "https://www.ti.com/lit/ds/symlink/drv8871.pdf",
                role: Role::Actuator,
                kinds: &[DHType::GpioOut],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "hdc3020",
                called: "HDC3020",
                what: "humidity and temperature sensor",
                datasheet: "https://www.ti.com/lit/ds/symlink/hdc3020.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x44, 0x47)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ina219",
                called: "INA219",
                what: "current and power monitor",
                datasheet: "https://www.ti.com/lit/ds/symlink/ina219.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x40, 0x4f)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ina226",
                called: "INA226",
                what: "current and power monitor",
                datasheet: "https://www.ti.com/lit/ds/symlink/ina226.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x40, 0x4F)],
                registers: INA226_REGISTERS,
                measures: INA226_MEASURES,
                settings: &["shunt"],
            },
            Part {
                number: "ina228",
                called: "INA228",
                what: "power, energy and charge monitor",
                datasheet: "https://www.ti.com/lit/ds/symlink/ina228.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x40, 0x4f)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ina260",
                called: "INA260",
                what: "current and power monitor with internal shunt",
                datasheet: "https://www.ti.com/lit/ds/symlink/ina260.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x40, 0x4f)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ina3221",
                called: "INA3221",
                what: "three-channel shunt and bus monitor",
                datasheet: "https://www.ti.com/lit/ds/symlink/ina3221.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x40, 0x43)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "ina901-sp",
                called: "INA901-SP",
                what: "radiation-hardened current-shunt amplifier",
                datasheet: "https://www.ti.com/lit/ds/symlink/ina901-sp.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Iio],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "lm71",
                called: "LM71",
                what: "temperature sensor",
                datasheet: "https://www.ti.com/lit/ds/symlink/lm71.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Spi, DHType::SpiTmass],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "opt3001",
                called: "OPT3001",
                what: "ambient light sensor",
                datasheet: "https://www.ti.com/lit/ds/symlink/opt3001.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x44, 0x47)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tca9548a",
                called: "TCA9548A",
                what: "eight-channel I2C switch",
                datasheet: "https://www.ti.com/lit/ds/symlink/tca9548a.pdf",
                role: Role::SensorActuator,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x70, 0x77)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tca9555",
                called: "TCA9555",
                what: "16-bit I/O expander",
                datasheet: "https://www.ti.com/lit/ds/symlink/tca9555.pdf",
                role: Role::SensorActuator,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x20, 0x27)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tmp101",
                called: "TMP101",
                what: "temperature sensor",
                datasheet: "https://www.ti.com/lit/ds/symlink/tmp101.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::I2cTmass],
                i2c_addresses: &[(0x48, 0x4A)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tmp102",
                called: "TMP102",
                what: "low-power temperature sensor",
                datasheet: "https://www.ti.com/lit/ds/symlink/tmp102.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::I2cTmass],
                i2c_addresses: &[(0x48, 0x4b)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tmp117",
                called: "TMP117",
                what: "high-accuracy temperature sensor",
                datasheet: "https://www.ti.com/lit/ds/symlink/tmp117.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::I2cTmass],
                i2c_addresses: &[(0x48, 0x4b)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tmp461-sp",
                called: "TMP461-SP",
                what: "radiation-hardened remote-diode temperature sensor",
                datasheet: "https://www.ti.com/lit/ds/symlink/tmp461-sp.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c, DHType::I2cTmass],
                i2c_addresses: &[(0x48, 0x50)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tps22918",
                called: "TPS22918",
                what: "load switch",
                datasheet: "https://www.ti.com/lit/ds/symlink/tps22918.pdf",
                role: Role::Actuator,
                kinds: &[DHType::GpioOut],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tps22965",
                called: "TPS22965",
                what: "load switch",
                datasheet: "https://www.ti.com/lit/ds/symlink/tps22965.pdf",
                role: Role::Actuator,
                kinds: &[DHType::GpioOut],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tps2553-1",
                called: "TPS2553-1",
                what: "current limiter",
                datasheet: "https://www.ti.com/lit/ds/symlink/tps2553.pdf",
                role: Role::SensorActuator,
                kinds: &[DHType::GpioIn, DHType::GpioOut, DHType::GpioInout],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "tps25940",
                called: "TPS25940",
                what: "eFuse with fault and power-good outputs",
                datasheet: "https://www.ti.com/lit/ds/symlink/tps25940.pdf",
                role: Role::SensorActuator,
                kinds: &[DHType::GpioIn, DHType::GpioOut, DHType::GpioInout],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "toshiba",
        called: "Toshiba",
        parts: &[Part {
            number: "tb6612fng",
            called: "TB6612FNG",
            what: "dual H-bridge motor driver",
            datasheet: "",
            role: Role::Actuator,
            kinds: &[DHType::GpioOut],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "tritech",
        called: "Tritech",
        parts: &[Part {
            number: "pa500",
            called: "PA500",
            what: "altimeter",
            datasheet: "https://www.tritech.co.uk/files/Manuals/Hardware-Manuals/0715-SOM-00002-02-Altimeter-MKII-Manual.pdf",
            role: Role::Sensor,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "u-blox",
        called: "u-blox",
        parts: &[
            Part {
                number: "max-m10s",
                called: "MAX-M10S",
                what: "GNSS receiver",
                datasheet: "https://content.u-blox.com/sites/default/files/MAX-M10S_DataSheet_UBX-20035208.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Serial, DHType::I2c],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "neo-m8n",
                called: "NEO-M8N",
                what: "GNSS receiver",
                datasheet: "https://content.u-blox.com/sites/default/files/NEO-M8-FW3_DataSheet_UBX-15031086.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Serial, DHType::I2c, DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "zed-f9p",
                called: "ZED-F9P",
                what: "multi-band RTK GNSS receiver",
                datasheet: "https://content.u-blox.com/sites/default/files/ZED-F9P-04B_DataSheet_UBX-21044850.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Serial, DHType::I2c, DHType::Spi],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "vaisala",
        called: "Vaisala",
        parts: &[Part {
            number: "wxt536",
            called: "WXT536",
            what: "weather transmitter",
            datasheet: "https://docs.vaisala.com/r/M211840EN-G/en-US/GUID-14C989C0-8199-42C7-AE98-6EE7CA6D9148",
            role: Role::Sensor,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
    Maker {
        name: "vishay",
        called: "Vishay",
        parts: &[
            Part {
                number: "bpw34",
                called: "BPW34",
                what: "silicon PIN photodiode, for a coarse sun sensor",
                datasheet: "https://www.vishay.com/docs/81521/bpw34.pdf",
                role: Role::Sensor,
                kinds: &[DHType::Iio],
                i2c_addresses: &[],
                registers: &[],
                measures: &[],
                settings: &[],
            },
            Part {
                number: "veml7700",
                called: "VEML7700",
                what: "ambient light sensor",
                datasheet: "https://www.vishay.com/docs/84286/veml7700.pdf",
                role: Role::Sensor,
                kinds: &[DHType::I2c],
                i2c_addresses: &[(0x10, 0x10)],
                registers: &[],
                measures: &[],
                settings: &[],
            },
        ],
    },
    Maker {
        name: "whoi",
        called: "Woods Hole Oceanographic Institution",
        parts: &[Part {
            number: "micromodem-2",
            called: "Micro-Modem 2",
            what: "acoustic modem",
            datasheet: "https://acomms.whoi.edu/micro-modem/",
            role: Role::SensorActuator,
            kinds: &[DHType::Serial],
            i2c_addresses: &[],
            registers: &[],
            measures: &[],
            settings: &[],
        }],
    },
];

/// Looks a maker up by the name a configuration writes for it.
///
/// # Arguments
///
/// * `name` - The maker's name, as written: `ti`.
///
/// # Returns
///
/// The maker, or `None` where TCS does not know it, [`UNKNOWN`] included.
pub fn maker(name: &str) -> Option<&'static Maker> {
    MAKERS.iter().find(|maker| maker.name == name)
}

impl Maker {
    /// Looks one of this maker's parts up by its number.
    ///
    /// # Arguments
    ///
    /// * `number` - The part's number, as written: `ina226`.
    ///
    /// # Returns
    ///
    /// The part, or `None` where TCS does not know it as this maker's.
    pub fn part(&self, number: &str) -> Option<&'static Part> {
        self.parts.iter().find(|part| part.number == number)
    }
}

/// What a search for a part asks: each part of it optional, an empty text
/// or no role asking nothing of that category.
///
/// What tcs-cfge's part finder sends, and the one statement of how a part
/// is matched, so that whatever else searches the table finds the same
/// parts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PartQuery<'q> {
    /// Whether it is read, driven or both, as its datasheet says; `None`
    /// for any.
    pub role: Option<Role>,
    /// Text found anywhere in what it is, its [`Part::what`]: `pressure`
    /// finds a barometric pressure sensor.
    pub kind: &'q str,
    /// Text found anywhere in its maker's name, as a configuration writes
    /// it or as the maker calls itself: `ti` or `texas`.
    pub maker: &'q str,
    /// Text found anywhere in its number, as a configuration writes it or
    /// as its maker writes it: `ina2` or `INA226`.
    pub part: &'q str,
}

impl PartQuery<'_> {
    /// Whether a part of a maker answers this query.
    ///
    /// # Arguments
    ///
    /// * `maker` - The part's maker.
    /// * `part`  - The part.
    ///
    /// # Returns
    ///
    /// Whether every category the query asks about matches, text without
    /// regard to its case.
    pub fn matches(&self, maker: &Maker, part: &Part) -> bool {
        self.role.is_none_or(|role| role == part.role)
            && holds(part.what, self.kind)
            && (holds(maker.name, self.maker)
                || holds(maker.called, self.maker))
            && (holds(part.number, self.part) || holds(part.called, self.part))
    }
}

/// Whether `text` holds `wanted` anywhere, without regard to case; empty
/// `wanted` is in every text.
///
/// Without allocating, which lowering both to compare would: the table's
/// names are ASCII, and a letter outside it is compared as it is.
///
/// # Arguments
///
/// * `text`   - What is searched.
/// * `wanted` - What is searched for, trimmed of spaces at either end.
///
/// # Returns
///
/// Whether it is there.
fn holds(text: &str, wanted: &str) -> bool {
    let wanted = wanted.trim().as_bytes();
    let text = text.as_bytes();
    wanted.is_empty()
        || text
            .windows(wanted.len())
            .any(|here| here.eq_ignore_ascii_case(wanted))
}

/// The parts a node of a type can be that answer a query, in the table's
/// order: makers in name order, and each maker's parts in name order.
///
/// # Arguments
///
/// * `kind`  - The node's type: only parts that can be one are found.
/// * `query` - What is asked of them.
///
/// # Returns
///
/// Each maker and part found. Each is as the table spells it, whatever
/// case the query was typed in, since that spelling is what a
/// configuration writes.
pub fn search<'q>(
    kind: DHType,
    query: PartQuery<'q>,
) -> impl Iterator<Item = (&'static Maker, &'static Part)> + 'q {
    MAKERS.iter().flat_map(move |maker| {
        maker
            .parts
            .iter()
            .filter(move |part| {
                part.kinds.contains(&kind) && query.matches(maker, part)
            })
            .map(move |part| (maker, part))
    })
}

/// The maker TCS knows a part number as, whoever a file says made it.
///
/// For a message to a file that puts a part under the wrong maker, which is
/// told the right one.
///
/// # Arguments
///
/// * `number` - The part's number, as written.
///
/// # Returns
///
/// The maker and the part, or `None` where no maker TCS knows makes it.
pub fn maker_of(number: &str) -> Option<(&'static Maker, &'static Part)> {
    MAKERS
        .iter()
        .find_map(|maker| maker.part(number).map(|part| (maker, part)))
}

/// The number of an `unk-` part number.
///
/// `unk-` and a whole number from 1, in decimal, with no leading zeros, so
/// that each number has one spelling and `unk-01` cannot be a second name
/// for `unk-1`.
///
/// # Arguments
///
/// * `number` - A part number, as written.
///
/// # Returns
///
/// The number, or `None` where `number` is not an `unk-` part number at all.
///
/// # Errors
///
/// Where `number` begins `unk-` but what follows is not a whole number from
/// 1 with no leading zeros: what is wrong with it, in words.
pub fn unk_number(number: &str) -> Option<Result<u32, String>> {
    let digits = number.strip_prefix(UNK_PREFIX)?;
    let bad = || {
        format!(
            "\"{number}\" is not a part number for an unknown part: write \
             \"{UNK_PREFIX}\" and a whole number from 1, with no leading \
             zeros, such as \"{UNK_PREFIX}1\""
        )
    };
    if digits.is_empty()
        || !digits.bytes().all(|b| b.is_ascii_digit())
        || digits.starts_with('0')
    {
        return Some(Err(bad()));
    }
    Some(digits.parse::<u32>().map_err(|_| bad()))
}

/// Why a maker's or a part's name cannot be one, if it cannot.
///
/// A name is written in lower case, so that each maker and each part has one
/// spelling and `TI` cannot be a second maker beside `ti`; and it is a word
/// of letters, digits and the punctuation part numbers use -- `-`, `_`, `.`,
/// `/`, `+` -- with no spaces, since it is a key in YAML and an attribute in
/// XML.
///
/// # Arguments
///
/// * `what` - `manufacturer` or `part`, for the message.
/// * `name` - The name, as written.
///
/// # Returns
///
/// What is wrong with it, in words, or `None` where it is a name.
pub fn badly_named(what: &str, name: &str) -> Option<String> {
    if name.is_empty() {
        return Some(format!("a {what} with no name: write its name"));
    }
    if name.chars().any(|c| c.is_ascii_uppercase()) {
        return Some(format!(
            "{what} \"{name}\" is written in capitals: write it in lower \
             case, \"{}\"",
            name.to_ascii_lowercase()
        ));
    }
    let allowed = |c: char| {
        c.is_ascii_lowercase()
            || c.is_ascii_digit()
            || matches!(c, '-' | '_' | '.' | '/' | '+')
    };
    if let Some(c) = name.chars().find(|&c| !allowed(c)) {
        return Some(format!(
            "{what} \"{name}\" has {c:?} in it: a {what}'s name is letters, \
             digits and - _ . / +, with no spaces"
        ));
    }
    None
}

/// What is wrong with a maker's name, as a file writes it, if anything.
///
/// # Arguments
///
/// * `name` - The maker's name.
///
/// # Returns
///
/// What is wrong, in words, or `None` for a maker's name. A maker TCS does
/// not know is a name: see the module's description.
pub fn maker_refused(name: &str) -> Option<String> {
    badly_named("manufacturer", name)
}

/// What is wrong with a part number under a maker, for a node of a kind, if
/// anything.
///
/// The one statement of what a part's place in a file is held to, which the
/// configuration's readers and the simulator file's both ask.
///
/// # Arguments
///
/// * `kind`   - The kind of node it is written under.
/// * `maker`  - The maker it is written under.
/// * `number` - The part number.
///
/// # Returns
///
/// What is wrong, in words, or `None` where the part may be there: a part
/// TCS knows, under its own maker and of a kind it can be; an `unk-` part
/// under any maker; or a part number TCS does not know.
pub fn part_refused(kind: DHType, maker: &str, number: &str) -> Option<String> {
    if let Some(why) = badly_named("part", number) {
        return Some(why);
    }
    if let Some(unk) = unk_number(number) {
        return unk.err();
    }
    let (made_by, part) = maker_of(number)?;
    if made_by.name != maker {
        return Some(format!(
            "part {number} is {}'s, so it is written under manufacturer {}, \
             and not under {maker}",
            made_by.called, made_by.name
        ));
    }
    if !part.kinds.contains(&kind) {
        let kinds: Vec<&str> =
            part.kinds.iter().map(|kind| kind.spelling()).collect();
        return Some(format!(
            "part {number}, {}'s {}, cannot be {} {} node: it can be {}",
            made_by.called,
            part.what,
            kind.article(),
            kind.spelling(),
            kinds.join(" or ")
        ));
    }
    None
}

/// The part TCS knows a node to be, where it knows it.
///
/// # Arguments
///
/// * `maker`  - The maker the node is under.
/// * `number` - The part number it is under.
///
/// # Returns
///
/// The part, or `None` where it is one TCS does not know, and so is not
/// checked against anything.
pub fn known(maker: &str, number: &str) -> Option<&'static Part> {
    self::maker(maker)?.part(number)
}

/// The address this table gives a part's datasheet, where it gives one.
///
/// # Arguments
///
/// * `maker`  - The maker the part is under.
/// * `number` - The part number.
///
/// # Returns
///
/// The address, or `None` for a part TCS does not know or one it knows no
/// address for: the parts a configuration may give a datasheet.
pub fn known_datasheet(maker: &str, number: &str) -> Option<&'static str> {
    known(maker, number)
        .map(|part| part.datasheet)
        .filter(|address| !address.is_empty())
}

/// What is wrong with a datasheet a configuration gives a part, at the
/// part's layer.
///
/// A configuration may give one only where this table gives none -- an
/// `unk-` part, or a part TCS knows without an address that answers -- so
/// that a part's datasheet is said in one place. The address is handed to
/// a browser as it stands, so it is a whole `https` address with nothing in
/// it to split.
///
/// # Arguments
///
/// * `maker`   - The maker the part is under.
/// * `number`  - The part number.
/// * `address` - The datasheet's address, as written.
///
/// # Returns
///
/// What is wrong, in words, or `None` where the part may have it.
pub fn datasheet_refused(
    maker: &str,
    number: &str,
    address: &str,
) -> Option<String> {
    if let Some(known) = known_datasheet(maker, number) {
        return Some(format!(
            "part {number}'s datasheet is known already, at {known}: leave \
             datasheet out"
        ));
    }
    if !address.starts_with("https://")
        || address.len() == "https://".len()
        || address.contains(char::is_whitespace)
    {
        return Some(format!(
            "part {number}'s datasheet, \"{address}\", is not a web address: \
             write the whole address, starting https://, with no spaces"
        ));
    }
    None
}

/// Where a part's datasheet is: this table's address, or the one its
/// configuration gives where the table has none.
///
/// # Arguments
///
/// * `maker`  - The maker the part is under.
/// * `number` - The part number.
/// * `given`  - The address the configuration gives it, if it gives one.
///
/// # Returns
///
/// The address, or `None` where neither says one.
pub fn datasheet<'a>(
    maker: &str,
    number: &str,
    given: Option<&'a str>,
) -> Option<&'a str> {
    known_datasheet(maker, number).or(given)
}

/// Whether an I2C address is one a part can answer at.
///
/// # Arguments
///
/// * `part`    - The part.
/// * `address` - The node's address.
///
/// # Returns
///
/// `true` where the part's addresses are not checked or `address` is one of
/// them.
pub fn answers_at(part: &Part, address: u16) -> bool {
    part.i2c_addresses.is_empty()
        || part
            .i2c_addresses
            .iter()
            .any(|&(low, high)| (low..=high).contains(&address))
}

/// What is wrong with a register a node names, against its part's
/// registers, if anything is.
///
/// # Arguments
///
/// * `part`     - The part.
/// * `register` - The register named.
/// * `bytes`    - The size given it.
/// * `written`  - Whether the node writes it, in its `setup`.
///
/// # Returns
///
/// A message naming the register and the part, for a register the part
/// does not have, a size not its own, or a write to one it does not let be
/// written; `None` where it is right, or the part's registers are not
/// stated.
pub fn register_refused(
    part: &Part,
    register: u8,
    bytes: u8,
    written: bool,
) -> Option<String> {
    if part.registers.is_empty() {
        return None;
    }
    let Some(stated) = part.registers.iter().find(|r| r.number == register)
    else {
        let has: Vec<String> = part
            .registers
            .iter()
            .map(|r| format!("{:#04x}", r.number))
            .collect();
        return Some(format!(
            "the {} has no register {register:#04x}: it has {}",
            part.number,
            has.join(", ")
        ));
    };
    if stated.bytes != bytes {
        return Some(format!(
            "the {}'s register {register:#04x}, {}, is {} bytes, not \
             {bytes}",
            part.number, stated.name, stated.bytes
        ));
    }
    if written && !stated.writable {
        let can: Vec<String> = part
            .registers
            .iter()
            .filter(|r| r.writable)
            .map(|r| format!("{:#04x}", r.number))
            .collect();
        return Some(format!(
            "the {}'s register {register:#04x}, {}, cannot be written: \
             only {} can",
            part.number,
            stated.name,
            can.join(", ")
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty query finds every part a node of the type can be, and only
    /// those; each category narrows it, text without regard to case; and
    /// what is found is spelled as the table spells it, whatever was typed.
    #[test]
    fn a_search_finds_parts_of_the_type_by_each_category_in_any_case() {
        let every: Vec<_> = search(DHType::I2c, PartQuery::default()).collect();
        let i2c = MAKERS
            .iter()
            .flat_map(|maker| maker.parts.iter())
            .filter(|part| part.kinds.contains(&DHType::I2c))
            .count();
        assert_eq!(every.len(), i2c);
        assert!(i2c > 0);

        let numbers = |query: PartQuery<'_>| -> Vec<(&str, &str)> {
            search(DHType::I2c, query)
                .map(|(maker, part)| (maker.name, part.number))
                .collect()
        };
        // By part, as a configuration writes it or as its maker does.
        for (typed, wanted) in [
            ("INA226", vec![("ti", "ina226")]),
            ("ina226", vec![("ti", "ina226")]),
            // Part of a number finds every number that holds it.
            ("Ina22", vec![("ti", "ina226"), ("ti", "ina228")]),
        ] {
            let found = numbers(PartQuery {
                part: typed,
                maker: "TEXAS",
                ..PartQuery::default()
            });
            assert_eq!(found, wanted, "{typed}");
        }
        // By kind, which narrows to parts whose description holds it.
        for (maker, number) in numbers(PartQuery {
            kind: "PRESSURE",
            ..PartQuery::default()
        }) {
            let part = known(maker, number).expect("in the table");
            assert!(part.what.contains("pressure"), "{number}");
        }
        // By role, exactly.
        let sensors = search(
            DHType::I2c,
            PartQuery {
                role: Some(Role::Sensor),
                ..PartQuery::default()
            },
        );
        for (_, part) in sensors {
            assert_eq!(part.role, Role::Sensor, "{}", part.number);
        }
        // And never a part the type cannot be: the INA226 is I2C alone.
        assert_eq!(
            search(
                DHType::Spi,
                PartQuery {
                    part: "ina226",
                    ..PartQuery::default()
                }
            )
            .count(),
            0
        );
        // Text that is in nothing finds nothing.
        assert_eq!(
            numbers(PartQuery {
                maker: "no such maker",
                ..PartQuery::default()
            }),
            vec![]
        );
    }

    #[test]
    fn makers_and_their_parts_are_in_name_order_and_named_well() {
        // The table is read by people and listed in messages, so its order
        // is the one a reader expects, and every name in it is one a file
        // may write.
        for pair in MAKERS.windows(2) {
            assert!(
                pair[0].name < pair[1].name,
                "{} {}",
                pair[0].name,
                pair[1].name
            );
        }
        for maker in MAKERS {
            assert_eq!(badly_named("manufacturer", maker.name), None);
            assert_ne!(maker.name, UNKNOWN);
            assert!(!maker.parts.is_empty(), "{}", maker.name);
            for pair in maker.parts.windows(2) {
                assert!(pair[0].number < pair[1].number);
            }
            for part in maker.parts {
                assert_eq!(badly_named("part", part.number), None);
                assert!(!part.number.starts_with(UNK_PREFIX));
                assert!(!part.kinds.is_empty(), "{}", part.number);
                assert!(part.kinds.iter().all(|kind| kind.is_hardware()));
                if !part.i2c_addresses.is_empty() {
                    assert!(part
                        .kinds
                        .iter()
                        .any(|kind| kind.reached_as() == DHType::I2c));
                }
                // An address a browser is handed as it stands: a whole
                // https one, with nothing in it a shell or the opener would
                // split.
                assert!(
                    part.datasheet.is_empty()
                        || (part.datasheet.starts_with("https://")
                            && !part.datasheet.contains(char::is_whitespace)),
                    "{}: {}",
                    part.number,
                    part.datasheet
                );
            }
        }
    }

    #[test]
    fn a_part_number_is_one_makers() {
        // A part number names one part, so a file that puts it under the
        // wrong maker can be told the right one.
        let mut numbers: Vec<&str> = MAKERS
            .iter()
            .flat_map(|maker| maker.parts.iter().map(|part| part.number))
            .collect();
        let all = numbers.len();
        numbers.sort();
        numbers.dedup();
        assert_eq!(numbers.len(), all);
        assert_eq!(maker_of("ina226").unwrap().0.name, "ti");
        assert!(maker_of("ina999").is_none());
    }

    #[test]
    fn an_unknown_part_number_is_unk_and_a_number_from_one() {
        assert_eq!(unk_number("ina226"), None);
        assert_eq!(unk_number("unk-1"), Some(Ok(1)));
        assert_eq!(unk_number("unk-42"), Some(Ok(42)));
        for bad in ["unk-", "unk-0", "unk-01", "unk-x", "unk--1", "unk-1a"] {
            assert!(matches!(unk_number(bad), Some(Err(_))), "{bad}");
        }
    }

    #[test]
    fn a_name_is_lower_case_with_no_spaces() {
        assert_eq!(badly_named("part", "ms5837-30ba"), None);
        assert!(badly_named("part", "INA226").unwrap().contains("ina226"));
        assert!(badly_named("manufacturer", "texas instruments").is_some());
        assert!(badly_named("manufacturer", "").is_some());
    }

    #[test]
    fn an_address_is_checked_only_where_the_part_gives_them() {
        let ina226 = maker("ti").unwrap().part("ina226").unwrap();
        assert!(answers_at(ina226, 0x40));
        assert!(answers_at(ina226, 0x4F));
        assert!(!answers_at(ina226, 0x50));
        let ants = maker("isispace").unwrap().part("ants").unwrap();
        assert!(answers_at(ants, 0x31));
    }

    #[test]
    fn every_device_kind_is_one_a_part_could_be() {
        // Every kind but network and device-file is a device.
        let devices: Vec<DHType> = DHType::ALL
            .into_iter()
            .filter(|kind| kind.is_hardware())
            .collect();
        assert_eq!(devices.len(), DHType::ALL.len() - 2);
        assert!(!DHType::Network.is_hardware());
        assert!(!DHType::DeviceFile.is_hardware());
    }
}
