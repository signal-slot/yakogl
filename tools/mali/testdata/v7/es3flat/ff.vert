#version 300 es
in highp vec4 a_pos; in highp vec4 a_v; in highp ivec4 a_i; in highp uvec4 a_u; flat out highp float a; flat out highp float b; flat out highp vec2 c; 
void main() { gl_Position = a_pos; a = a_v.x; b = a_v.y; c = a_v.zw; }
