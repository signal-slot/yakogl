precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute float in0;
varying vec3 v_out0;
ivec3 out0;


void main()
{
    
    out0 = ivec3(in0);
    gl_Position = dEQP_Position;
v_out0 = vec3(out0);

}
