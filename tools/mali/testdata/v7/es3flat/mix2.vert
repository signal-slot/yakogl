#version 300 es
in highp vec4 a_pos; in highp vec4 a_v; in highp ivec4 a_i; in highp uvec4 a_u; flat out highp uint a; flat out mediump int b; out highp vec4 c; 
void main() { gl_Position = a_pos; a = a_u.y; b = a_i.x; c = a_v; }
