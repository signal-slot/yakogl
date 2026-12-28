#version 300 es
in highp vec4 a_pos; in highp vec4 a_v; in highp ivec4 a_i; in highp uvec4 a_u; flat out mediump ivec3 x; 
void main() { gl_Position = a_pos; x = a_i.xyz; }
