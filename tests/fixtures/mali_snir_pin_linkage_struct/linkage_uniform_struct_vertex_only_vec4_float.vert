attribute highp vec4 dEQP_Position;

struct Struct {mediump vec4 a; mediump float b;};
uniform Struct val;
varying mediump float res;
void main()
{
    res = val.a.x + val.b;
    gl_Position = dEQP_Position;

}
