#version 100
precision highp float;
precision highp int;
bool isOk (bool a, bool b)   { return (a == b); }
uniform bool ref_out0;
bool out0;

void main()
{
    const bool cval = lessThan(ivec4 (1), ivec4 (2)).w;
    out0 = cval;
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
