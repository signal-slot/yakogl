#version 100
precision highp float;
precision highp int;

attribute highp vec4 dEQP_Position;
attribute vec2 a_in0;
varying vec2 in0;
attribute vec2 a_in1;
varying vec2 v_in1;
attribute float a_in2;
varying float in2;
attribute float a_in3;
varying float in3;
attribute float a_in4;
varying float v_in4;
attribute float a_in5;
varying float v_in5;
attribute float a_in6;
varying float v_in6;

void main()
{
    gl_Position = dEQP_Position;
    in0 = a_in0;
    v_in1 = a_in1;
    in2 = a_in2;
    in3 = a_in3;
    v_in4 = a_in4;
    v_in5 = a_in5;
    v_in6 = a_in6;
}
