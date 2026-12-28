#version 300 es
in highp vec4 a_pos; in highp vec4 a_v;
flat out highp uvec4 v; void main(){ gl_Position=a_pos; v=uvec4(1u); v.yz=uvec2(a_v.xy); }
