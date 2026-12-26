/* an array of structures of samplers only, read in part, between plain samplers: a shape written for this set */
attribute vec4 pos;
varying vec2 v_uv;
void main() { gl_Position = pos; v_uv = pos.xy; }
