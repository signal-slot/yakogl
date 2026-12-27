/* structures of values and samplers between plain samplers, one structure's sampler unread: a shape written for this set */
attribute vec4 pos;
varying vec2 v_uv;
void main() { gl_Position = pos; v_uv = pos.xy; }
