#version 300 es
in vec4 a; in vec4 b; out vec4 vh; void main() { vh = b; gl_Position = a; }
