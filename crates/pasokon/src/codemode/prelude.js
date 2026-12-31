(function (call, attach, log, sleepNative, issue, tools) {
  "use strict";
  const defineProperty = Object.defineProperty;
  const ErrorCtor = Error;
  defineProperty(ErrorCtor, "prepareStackTrace", {
    value: undefined,
    writable: false,
    configurable: false,
  });
  const root = globalThis;
  const stringify = JSON.stringify;
  const parse = JSON.parse;
  const objectPrototype = Object.prototype;
  const arrayPrototype = Array.prototype;
  const hasOwn = Object.prototype.hasOwnProperty;
  const getPrototype = Object.getPrototypeOf;
  const arrayIsArray = Array.isArray;
  const freeze = Object.freeze;
  const isFiniteNumber = Number.isFinite;
  const StringCtor = String;
  const TypeErrorCtor = TypeError;
  const errorMap = new WeakMap();
  const weakGet = WeakMap.prototype.get.bind(errorMap);
  const weakSet = WeakMap.prototype.set.bind(errorMap);

  function markerError(raw) {
    if (typeof raw !== "string") return null;
    let data;
    try {
      data = parse(raw);
    } catch (_) {
      return null;
    }
    if (data === null || typeof data !== "object") return null;
    if (
      typeof data.id !== "number" ||
      typeof data.code !== "string" ||
      typeof data.message !== "string"
    ) {
      return null;
    }
    const error = new ErrorCtor(data.message);
    error.code = data.code;
    if (typeof data.tool === "string") error.tool = data.tool;
    weakSet(error, data.id);
    return error;
  }

  function hasScriptFrame(stack) {
    return typeof stack === "string" && stack.indexOf("script.js:") !== -1;
  }

  function decodeThrown(raw, callStack) {
    const error = markerError(raw);
    if (error === null) return raw;
    if (!hasScriptFrame(callStack)) return error;
    try {
      if (!hasScriptFrame(error.stack)) error.stack = callStack;
    } catch (_) {}
    return error;
  }

  function localError(code, message, tool) {
    const raw = issue(code, message, tool === undefined ? "" : tool);
    const error = markerError(raw);
    return error === null ? new ErrorCtor(message) : error;
  }

  function encodeValue(value) {
    const hidden = [];
    const prototypes = [objectPrototype, arrayPrototype];
    for (let index = 0; index < prototypes.length; index++) {
      const prototype = prototypes[index];
      if (hasOwn.call(prototype, "toJSON")) {
        hidden.push([prototype, prototype.toJSON]);
        prototype.toJSON = undefined;
      }
    }
    let text;
    try {
      text = stringify(value);
    } finally {
      for (let index = 0; index < hidden.length; index++) {
        try {
          hidden[index][0].toJSON = hidden[index][1];
        } catch (_) {}
      }
    }
    if (typeof text !== "string") {
      throw new TypeErrorCtor("The value cannot be written as JSON.");
    }
    return text;
  }

  function isPlainObject(value) {
    if (value === null || typeof value !== "object" || arrayIsArray(value)) {
      return false;
    }
    const proto = getPrototype(value);
    return proto === objectPrototype || proto === null;
  }

  function argumentsJson(tool, value) {
    const arg = value === undefined ? {} : value;
    if (!isPlainObject(arg)) {
      throw localError(
        "invalid_input",
        "The arguments must be a plain object.",
        tool
      );
    }
    try {
      return encodeValue(arg);
    } catch (_) {
      throw localError(
        "invalid_input",
        "The arguments could not be written as JSON.",
        tool
      );
    }
  }

  const pasokon = {};
  for (let index = 0; index < tools.length; index++) {
    const tool = tools[index][0];
    const camel = tools[index][1];
    const method = async function (value) {
      const callStack = new ErrorCtor().stack;
      const json = argumentsJson(tool, value);
      let text;
      try {
        text = await call(tool, json);
      } catch (raw) {
        throw decodeThrown(raw, callStack);
      }
      return parse(text);
    };
    freeze(method);
    pasokon[camel] = method;
  }

  const attachImage = async function (value) {
    const callStack = new ErrorCtor().stack;
    const json = argumentsJson("attachImage", value);
    try {
      return attach(json);
    } catch (raw) {
      throw decodeThrown(raw, callStack);
    }
  };
  freeze(attachImage);
  pasokon.attachImage = attachImage;
  freeze(pasokon);

  function formatPart(value) {
    if (typeof value === "string") return value;
    if (value instanceof ErrorCtor) {
      const name = typeof value.name === "string" ? value.name : "Error";
      const message = typeof value.message === "string" ? value.message : "";
      return name + ": " + message;
    }
    try {
      const text = stringify(value);
      if (typeof text === "string") return text;
    } catch (_) {}
    return StringCtor(value);
  }

  function formatLine(prefix, args) {
    let line = prefix;
    for (let index = 0; index < args.length; index++) {
      if (index > 0) line += " ";
      line += formatPart(args[index]);
    }
    return line;
  }

  function logger(prefix) {
    const method = function () {
      log(formatLine(prefix, arguments));
    };
    freeze(method);
    return method;
  }

  const consoleObj = { log: logger(""), info: logger(""), debug: logger(""), warn: logger("warn: "), error: logger("error: ") };
  freeze(consoleObj);

  const sleep = async function (ms) {
    if (typeof ms !== "number" || !isFiniteNumber(ms) || ms < 0 || ms > 300000) {
      throw localError("invalid_input", "sleep takes a number from 0 to 300000.", "sleep");
    }
    await sleepNative(ms);
  };
  freeze(sleep);

  const denied = ["Atomics", "SharedArrayBuffer", "WebAssembly"];
  for (let index = 0; index < denied.length; index++) {
    const name = denied[index];
    if (name in root) {
      try { delete root[name]; } catch (_) {
        try { defineProperty(root, name, { value: undefined, writable: false, configurable: false }); } catch (_) {}
      }
    }
  }

  function defineGlobal(name, value) {
    defineProperty(root, name, {
      value: value,
      writable: false,
      configurable: false,
      enumerable: false,
    });
  }
  defineGlobal("pasokon", pasokon);
  defineGlobal("console", consoleObj);
  defineGlobal("sleep", sleep);

  function errorId(value) {
    if (value === null || (typeof value !== "object" && typeof value !== "function")) return 0;
    try {
      const id = weakGet(value);
      return typeof id === "number" ? id : 0;
    } catch (_) {
      return 0;
    }
  }

  function encodeResult(value) {
    if (value === undefined || typeof value === "function") return "null";
    return encodeValue(value);
  }

  return freeze({ errorId: freeze(errorId), encodeResult: freeze(encodeResult) });
})
