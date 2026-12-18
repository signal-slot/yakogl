#version 100
precision mediump float;
precision mediump int;

bool isOk (vec3 a, ivec3 b) { return (ivec3(floor(a + 0.5)) == b); }

varying vec3 v_out0;
uniform ivec3 ref_out0;

void main()
{
    bool RES = isOk(v_out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);
}
