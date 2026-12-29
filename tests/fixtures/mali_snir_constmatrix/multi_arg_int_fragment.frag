precision mediump float;
precision mediump int;
bool isOk (int a, int b)     { return (a == b); }
varying vec4 v_in0;
uniform int ref_out0;
int out0;


int sum(ivec4 v) { return (v.x + v.y + v.z + v.w); }

int func (int a, ivec3 b, ivec2 c, ivec2 d, ivec4 e)
{
    return -sum(ivec4(a, b) + ivec4(c, d)) + sum(e);
}

void main()
{
    ivec4 in0 = ivec4(v_in0 * 1.0025);

    out0 = func(in0.y, in0.xzw, in0.wz, in0.yx, in0);
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
