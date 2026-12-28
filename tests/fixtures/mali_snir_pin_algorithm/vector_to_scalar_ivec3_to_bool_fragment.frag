precision mediump float;
precision mediump int;

bool isOk (bool a, bool b)   { return (a == b); }
varying vec3 v_in0;
uniform bool ref_out0;
bool out0;


void main()
{
    ivec3 in0 = ivec3(v_in0 * 1.0025);

    out0 = bool(in0);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
