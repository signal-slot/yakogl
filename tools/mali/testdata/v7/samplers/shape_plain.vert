/* plain samplers passed to one function: a shape written for this set */
attribute vec4 pos;
varying vec2 v_uv;
void main() { gl_Position = pos; v_uv = pos.xy; }
