attribute highp vec4 dEQP_Position;

struct Struct {bvec2 a; mediump vec2 b;};
uniform Struct val;
varying mediump float res;
void main()
{
    res = float(val.a.x);
    gl_Position = dEQP_Position;

}
