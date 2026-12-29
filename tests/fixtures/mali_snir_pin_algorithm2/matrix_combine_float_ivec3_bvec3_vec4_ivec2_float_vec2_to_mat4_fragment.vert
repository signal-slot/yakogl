#version 100
precision highp float;
precision highp int;

attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float in0;
attribute vec3 a_in1;
varying vec3 v_in1;
attribute vec3 a_in2;
varying vec3 v_in2;
attribute vec4 a_in3;
varying vec4 in3;
attribute vec2 a_in4;
varying vec2 v_in4;
attribute float a_in5;
varying float in5;
attribute vec2 a_in6;
varying vec2 in6;

void main()
{
    gl_Position = dEQP_Position;
    in0 = a_in0;
    v_in1 = a_in1;
    v_in2 = a_in2;
    in3 = a_in3;
    v_in4 = a_in4;
    in5 = a_in5;
    in6 = a_in6;
}
