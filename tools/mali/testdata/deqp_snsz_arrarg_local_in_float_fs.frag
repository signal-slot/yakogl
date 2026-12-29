precision mediump float;
bool isOk (vec4 a, vec4 b, float eps) { return all(lessThanEqual(abs(a-b), (eps*abs(b) + eps))); }
varying vec4 in0;
uniform vec4 ref_out0;
vec4 out0;


float func (in float a[4])
{
    a[0] = -1.0;
    a[2] = -4.0;
    a[3] = -3.0 * a[1];
    return a[0];
}

void main()
{
    float arr[4];
    arr[0] = in0.x;
    arr[1] = in0.y;
    arr[2] = in0.z;
    arr[3] = in0.w;
    float f = func(arr);
    out0 = f * vec4(arr[0], arr[1], arr[2], arr[3]);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
