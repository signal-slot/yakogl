#version 100
attribute vec4 a_pos;
varying vec4 v;
void main() {
  v = a_pos * 0.5 + 0.5;
  gl_Position = a_pos;
}
