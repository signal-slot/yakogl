#version 300 es
in highp vec4 a_pos; in highp vec4 a_v; in highp ivec4 a_i; in highp uvec4 a_u; out highp vec2 a; flat out highp ivec2 b; flat out highp float c; out mediump float d; 
void main() { gl_Position = a_pos; a = a_v.xy; b = a_i.xy; c = a_v.z; d = a_v.w; }
