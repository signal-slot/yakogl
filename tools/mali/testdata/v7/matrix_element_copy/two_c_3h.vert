attribute vec4 a; attribute vec4 b; varying highp vec4 vh; varying mediump vec4 vm; void main() { vh = b; vm = a; gl_Position = b; }
