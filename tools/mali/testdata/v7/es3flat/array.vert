#version 300 es
in highp vec4 a_pos; in highp vec4 a_v;
flat out highp float v[3]; void main(){ gl_Position=a_pos; v[0]=a_v.x; v[1]=a_v.y; v[2]=a_v.z; }
