#version 100
precision mediump float;
precision mediump int;

bool isOk (vec2 a, ivec2 b) { return (ivec2(floor(a + 0.5)) == b); }

varying vec2 v_out0;
uniform ivec2 ref_out0;

void main()
{
    bool RES = isOk(v_out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);
}
