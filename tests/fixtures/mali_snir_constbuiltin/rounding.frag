#version 100
precision highp float;
varying highp vec4 v_smooth;
varying highp vec4 v_mix;
varying highp vec4 v_angle;
varying highp vec4 v_comp;
varying highp vec4 v_step;

void main()
{
    gl_FragColor = v_smooth + v_mix + v_angle + v_comp + v_step;
}
